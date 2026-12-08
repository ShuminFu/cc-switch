//! Gemini Native format conversion module.
//!
//! Converts Anthropic Messages requests to Gemini `generateContent` requests,
//! and Gemini `GenerateContentResponse` payloads back to Anthropic Messages
//! responses for Claude-compatible clients.

use super::gemini_schema::build_gemini_function_declaration;
use super::gemini_shadow::{GeminiAssistantTurn, GeminiShadowStore, GeminiToolCallMeta};
use crate::proxy::error::ProxyError;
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

    let messages = body.get("messages").and_then(|value| value.as_array());

    let system_instruction = build_system_instruction(
        body.get("system"),
        messages.map(|messages| messages.as_slice()),
    )?;
    if let Some(system) = system_instruction {
        result["systemInstruction"] = system;
    }

    if let Some(messages) = messages {
        result["contents"] = json!(convert_messages_to_contents(messages, &shadow_turns)?);
    }

    let mut generation_config = build_generation_config(&body);
    if let Some(thinking_config) = gemini_thinking_config(&body) {
        generation_config.get_or_insert_with(|| json!({}))["thinkingConfig"] = thinking_config;
    }
    if let Some(generation_config) = generation_config {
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
    if let Some(block_reason) = body
        .get("promptFeedback")
        .and_then(|value| value.get("blockReason"))
        .and_then(|value| value.as_str())
    {
        let text = format!("Request blocked by Gemini safety filters: {block_reason}");
        return Ok(json!({
            "id": body.get("responseId").and_then(|value| value.as_str()).unwrap_or(""),
            "type": "message",
            "role": "assistant",
            "content": [{ "type": "text", "text": text }],
            "model": body.get("modelVersion").and_then(|value| value.as_str()).unwrap_or(""),
            "stop_reason": "refusal",
            "stop_sequence": Value::Null,
            "usage": build_anthropic_usage(body.get("usageMetadata"))
        }));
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

    let mut content = Vec::new();
    let mut has_tool_use = false;

    for part in &rectified_parts {
        if part.get("thought").and_then(|value| value.as_bool()) == Some(true) {
            continue;
        }

        if let Some(text) = part.get("text").and_then(|value| value.as_str()) {
            if !text.is_empty() {
                content.push(json!({
                    "type": "text",
                    "text": text
                }));
            }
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
            content.push(json!({
                "type": "tool_use",
                "id": id,
                "name": function_call.get("name").and_then(|value| value.as_str()).unwrap_or(""),
                "input": function_call.get("args").cloned().unwrap_or_else(|| json!({}))
            }));
        }
    }

    let finish_reason = candidate
        .get("finishReason")
        .and_then(|value| value.as_str());
    let stop_reason = map_gemini_finish_reason(finish_reason, has_tool_use, false);

    // A tool-call failure (MALFORMED_FUNCTION_CALL, ...) usually arrives with
    // no parts. Surface it as text so the client does not see an empty turn.
    let notice_text = if content.is_empty() {
        gemini_finish_notice(
            finish_reason,
            candidate
                .get("finishMessage")
                .and_then(|value| value.as_str()),
        )
    } else {
        None
    };
    if let Some(notice) = &notice_text {
        content.push(json!({ "type": "text", "text": notice }));
    }

    let anthropic_response = json!({
        "id": body.get("responseId").and_then(|value| value.as_str()).unwrap_or(""),
        "type": "message",
        "role": "assistant",
        "content": content,
        "model": body.get("modelVersion").and_then(|value| value.as_str()).unwrap_or(""),
        "stop_reason": stop_reason,
        "stop_sequence": Value::Null,
        "usage": build_anthropic_usage(body.get("usageMetadata"))
    });

    // A notice turn is recorded with the notice text (the client keeps it as
    // the assistant message), even when the candidate carries no `content`.
    let shadow_content = match (candidate.get("content"), &notice_text) {
        (Some(content), None) => {
            let mut shadow_content = content.clone();
            if let Some(parts_value) = shadow_content.get_mut("parts") {
                *parts_value = json!(rectified_parts.clone());
            }
            Some(shadow_content)
        }
        (content, Some(notice)) => {
            let mut shadow_content = content
                .filter(|content| content.is_object())
                .cloned()
                .unwrap_or_else(|| json!({ "role": "model" }));
            let mut shadow_parts = rectified_parts.clone();
            shadow_parts.push(json!({ "text": notice }));
            shadow_content["parts"] = json!(shadow_parts);
            Some(shadow_content)
        }
        (None, None) => None,
    };

    if let (Some(store), Some(provider_id), Some(session_id), Some(shadow_content)) =
        (shadow_store, provider_id, session_id, shadow_content)
    {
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
        // Only the top-level `system` field carries Claude Code's rotating
        // billing header line; strip it so the prompt prefix stays stable.
        collect_system_texts(system, &mut texts, true)?;
    }

    if let Some(messages) = messages {
        for message in messages {
            if message.get("role").and_then(|value| value.as_str()) != Some("system") {
                continue;
            }
            if let Some(content) = message.get("content") {
                collect_system_texts(content, &mut texts, false)?;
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

/// Collect system text from a string or an array of text blocks.
///
/// With `strip_billing_header`, a leading Claude Code
/// `x-anthropic-billing-header: …; cch=…` line is removed from the string and
/// from each text block (see
/// [`super::transform::strip_leading_anthropic_billing_header`]): it rotates on
/// every request, and `systemInstruction` is the very start of the Gemini
/// prompt, so forwarding it defeats implicit prefix caching (#2350). Texts
/// that become empty are skipped. Only the top-level `system` field sets the
/// flag; `role:"system"` messages are forwarded verbatim.
fn collect_system_texts(
    value: &Value,
    texts: &mut Vec<String>,
    strip_billing_header: bool,
) -> Result<(), ProxyError> {
    let normalize = |text: &str| -> Option<String> {
        let text = if strip_billing_header {
            super::transform::strip_leading_anthropic_billing_header(text)
        } else {
            text
        };
        (!text.is_empty()).then(|| text.to_string())
    };

    if let Some(text) = value.as_str() {
        texts.extend(normalize(text));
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
            .filter_map(normalize),
    );

    Ok(())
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

    if config.is_empty() {
        None
    } else {
        Some(Value::Object(config))
    }
}

/// How a Gemini model family takes a thinking setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeminiThinkingFamily {
    /// Gemini 3: `thinkingLevel`. Only `"low"` and `"high"` are sent (Pro
    /// accepts no other value); the default is high.
    Level,
    /// Gemini 2.5: `thinkingBudget` within `min..=max`, `-1` for dynamic
    /// thinking, and `0` to disable it where `can_disable`.
    Budget {
        min: i64,
        max: i64,
        can_disable: bool,
    },
}

impl GeminiThinkingFamily {
    fn for_model(model: &str) -> Option<Self> {
        let model = crate::proxy::gemini_url::normalize_gemini_model_id(model).to_lowercase();
        // Image, speech, live-audio and embedding variants do not think.
        if ["-image", "-tts", "-live", "native-audio", "embedding"]
            .iter()
            .any(|marker| model.contains(marker))
        {
            return None;
        }

        if model.starts_with("gemini-3") {
            Some(Self::Level)
        } else if model.starts_with("gemini-2.5-flash-lite") {
            Some(Self::Budget {
                min: 512,
                max: 24_576,
                can_disable: true,
            })
        } else if model.starts_with("gemini-2.5-flash") {
            Some(Self::Budget {
                min: 1,
                max: 24_576,
                can_disable: true,
            })
        } else if model.starts_with("gemini-2.5-pro") {
            Some(Self::Budget {
                min: 128,
                max: 32_768,
                can_disable: false,
            })
        } else {
            // gemini-2.0, gemma, `*-latest` aliases and unknown models.
            None
        }
    }
}

/// Budgets at or above this map to dynamic thinking (`-1`) on Gemini 2.5:
/// Claude Code's large default budget must not force the maximum budget on
/// every turn.
const GEMINI_DYNAMIC_THINKING_THRESHOLD: i64 = 24_576;

/// Below this Anthropic budget, Gemini 3 is asked for `thinkingLevel: "low"`.
const GEMINI_LOW_THINKING_LEVEL_BUDGET: i64 = 4_000;

/// Map Anthropic `thinking` / `output_config.effort` to a Gemini
/// `generationConfig.thinkingConfig` for the upstream model in
/// `body["model"]` (already mapped by the forwarder).
///
/// Precedence: `thinking.type: "disabled"`, then a known
/// `output_config.effort` (`low`/`medium`/`high`/`max`), then
/// `thinking.type: "enabled"` with its `budget_tokens`, then `"adaptive"`.
/// Returns `None` (no thinkingConfig, today's behaviour) for models without a
/// known thinking control and for requests without thinking settings. Never
/// sets both `thinkingBudget` and `thinkingLevel`.
///
/// A pure function of the request body, so callers can extend the returned
/// object (e.g. with `includeThoughts`).
fn gemini_thinking_config(body: &Value) -> Option<Value> {
    let family = GeminiThinkingFamily::for_model(body.get("model")?.as_str()?)?;
    let thinking = body.get("thinking");
    let thinking_type = thinking
        .and_then(|thinking| thinking.get("type"))
        .and_then(Value::as_str);

    if thinking_type == Some("disabled") {
        return match family {
            GeminiThinkingFamily::Budget {
                can_disable: true, ..
            } => Some(json!({ "thinkingBudget": 0 })),
            _ => None,
        };
    }

    let effort = body
        .pointer("/output_config/effort")
        .and_then(Value::as_str)
        .filter(|effort| matches!(*effort, "low" | "medium" | "high" | "max"));
    if let Some(effort) = effort {
        return Some(match family {
            GeminiThinkingFamily::Level => {
                let level = if effort == "low" { "low" } else { "high" };
                json!({ "thinkingLevel": level })
            }
            GeminiThinkingFamily::Budget { min, max, .. } => {
                let budget = match effort {
                    "low" => 2_048,
                    "medium" => 8_192,
                    "high" => 24_576,
                    _ => max,
                };
                json!({ "thinkingBudget": budget.clamp(min, max) })
            }
        });
    }

    match thinking_type {
        Some("enabled") => {
            let budget = thinking
                .and_then(|thinking| thinking.get("budget_tokens"))
                .and_then(Value::as_i64);
            match family {
                GeminiThinkingFamily::Level => budget
                    .filter(|budget| *budget < GEMINI_LOW_THINKING_LEVEL_BUDGET)
                    .map(|_| json!({ "thinkingLevel": "low" })),
                GeminiThinkingFamily::Budget { min, max, .. } => {
                    let budget = match budget {
                        Some(budget) if budget < GEMINI_DYNAMIC_THINKING_THRESHOLD => {
                            budget.clamp(min, max)
                        }
                        _ => -1,
                    };
                    Some(json!({ "thinkingBudget": budget }))
                }
            }
        }
        Some("adaptive") => match family {
            GeminiThinkingFamily::Level => None,
            GeminiThinkingFamily::Budget { .. } => Some(json!({ "thinkingBudget": -1 })),
        },
        _ => None,
    }
}

fn convert_messages_to_contents(
    messages: &[Value],
    shadow_turns: &[GeminiAssistantTurn],
) -> Result<Vec<Value>, ProxyError> {
    let mut contents = Vec::new();
    // Indices into the full `shadow_turns` slice; a turn replays at most once.
    let mut used_shadow_indices = HashSet::new();
    let total_assistant_messages = messages
        .iter()
        .filter(|message| message.get("role").and_then(|value| value.as_str()) == Some("assistant"))
        .count();
    // Positional candidates come from the tail window: the last K shadow
    // turns line up with the last K assistant messages of the request. A
    // candidate is only used after `shadow_turn_matches_message` accepts it.
    let window_len = shadow_turns.len().min(total_assistant_messages);
    let window_start = shadow_turns.len() - window_len;
    let shadow_turn_keys: Vec<ShadowTurnKeys> =
        shadow_turns.iter().map(ShadowTurnKeys::from_turn).collect();

    // Build tool name and thought_signature maps from shadow store.
    // These are used to resolve tool_result→functionResponse names and to
    // attach thought signatures when replaying tool_use→functionCall.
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
        }
    }

    let shadow_start_index = total_assistant_messages - window_len;
    let mut assistant_seen_index = 0usize;

    for message in messages {
        let role = message
            .get("role")
            .and_then(|value| value.as_str())
            .unwrap_or("user");
        if role == "system" {
            continue;
        }

        let gemini_role = if role == "assistant" { "model" } else { "user" };

        let ConvertedParts {
            parts,
            tool_result_media,
        } = if role == "assistant" {
            let positional_shadow_index = assistant_seen_index
                .checked_sub(shadow_start_index)
                .map(|offset| window_start + offset)
                .filter(|index| *index < shadow_turns.len());
            assistant_seen_index += 1;
            let shadow_index = select_shadow_turn_for_assistant_message(
                &AssistantMessageKeys::from_content(message.get("content")),
                &shadow_turn_keys,
                positional_shadow_index,
                &used_shadow_indices,
            );

            if let Some(index) = shadow_index {
                used_shadow_indices.insert(index);
                let shadow_turn = &shadow_turns[index];
                merge_tool_names_from_shadow(shadow_turn, &mut tool_name_by_id);
                merge_thought_signatures_from_shadow(shadow_turn, &mut thought_signature_by_id);
                if let Some(parts) = shadow_parts(&shadow_turn.assistant_content) {
                    ConvertedParts::parts_only(parts)
                } else {
                    convert_message_content_to_parts(
                        message.get("content"),
                        role,
                        &mut tool_name_by_id,
                        &thought_signature_by_id,
                    )?
                }
            } else {
                convert_message_content_to_parts(
                    message.get("content"),
                    role,
                    &mut tool_name_by_id,
                    &thought_signature_by_id,
                )?
            }
        } else {
            convert_message_content_to_parts(
                message.get("content"),
                role,
                &mut tool_name_by_id,
                &thought_signature_by_id,
            )?
        };

        if role == "assistant" {
            merge_tool_names_from_parts(&parts, &mut tool_name_by_id);
        }

        push_content_with_tool_result_media(&mut contents, gemini_role, parts, tool_result_media);
    }

    Ok(contents)
}

/// Push one converted Anthropic message as Gemini content.
///
/// Gemini has no media slot inside `functionResponse.response`, so images and
/// documents returned by tools travel as sibling `inlineData` parts in the same
/// user turn, after every `functionResponse` part of that turn. This is the
/// shape gemini-cli uses for multimodal tool results, and keeping all
/// `functionResponse` parts first keeps parallel tool responses contiguous.
///
/// Whether every Gemini-compatible upstream accepts sibling media cannot be
/// verified here. If one rejects it, the fallback is to send the media in a
/// following user turn instead: drop the `parts.extend(..)` line and push
/// `{"role": "user", "parts": tool_result_media}` after this content when the
/// media list is non-empty. All placement lives in this helper.
fn push_content_with_tool_result_media(
    contents: &mut Vec<Value>,
    role: &str,
    mut parts: Vec<Value>,
    tool_result_media: Vec<Value>,
) {
    parts.extend(tool_result_media);
    contents.push(json!({
        "role": role,
        "parts": parts
    }));
}

/// Matching keys of one assistant message of the request.
struct AssistantMessageKeys {
    /// Non-empty `tool_use` ids.
    tool_use_ids: HashSet<String>,
    /// `tool_use` names, raw and suffix-normalized.
    tool_use_names: HashSet<String>,
    /// Whether the message has any `tool_use` block (with or without an id).
    has_tool_use: bool,
    /// See [`message_visible_text`].
    visible_text: String,
}

impl AssistantMessageKeys {
    fn from_content(content: Option<&Value>) -> Self {
        let (tool_use_ids, tool_use_names) = extract_assistant_tool_use_keys(content);
        let has_tool_use = content.and_then(Value::as_array).is_some_and(|blocks| {
            blocks
                .iter()
                .any(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"))
        });
        Self {
            tool_use_ids,
            tool_use_names,
            has_tool_use,
            visible_text: message_visible_text(content),
        }
    }
}

/// Matching keys of one shadow turn, computed once per request.
struct ShadowTurnKeys<'a> {
    tool_ids: HashSet<&'a str>,
    tool_names: HashSet<&'a str>,
    has_tool_calls: bool,
    visible_text: String,
}

impl<'a> ShadowTurnKeys<'a> {
    fn from_turn(turn: &'a GeminiAssistantTurn) -> Self {
        Self {
            tool_ids: shadow_turn_tool_ids(turn),
            tool_names: shadow_turn_tool_names(turn),
            has_tool_calls: !turn.tool_calls.is_empty()
                || shadow_turn_parts(turn)
                    .iter()
                    .any(|part| part.get("functionCall").is_some()),
            visible_text: shadow_turn_visible_text(turn),
        }
    }
}

/// The recorded Gemini parts of a shadow turn (`{"parts": [...]}` or a bare
/// array).
fn shadow_turn_parts(turn: &GeminiAssistantTurn) -> &[Value] {
    turn.assistant_content
        .get("parts")
        .and_then(Value::as_array)
        .or_else(|| turn.assistant_content.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// Tool-call ids of a shadow turn, from its tool-call metadata and from its
/// `functionCall` parts (older records and tests store no metadata).
fn shadow_turn_tool_ids(turn: &GeminiAssistantTurn) -> HashSet<&str> {
    let from_meta = turn
        .tool_calls
        .iter()
        .filter_map(|tool_call| tool_call.id.as_deref());
    let from_parts = shadow_turn_parts(turn)
        .iter()
        .filter_map(|part| part.get("functionCall")?.get("id")?.as_str());
    from_meta
        .chain(from_parts)
        .filter(|id| !id.is_empty())
        .collect()
}

/// Tool names of a shadow turn, from metadata and `functionCall` parts.
fn shadow_turn_tool_names(turn: &GeminiAssistantTurn) -> HashSet<&str> {
    let from_meta = turn
        .tool_calls
        .iter()
        .map(|tool_call| tool_call.name.as_str());
    let from_parts = shadow_turn_parts(turn)
        .iter()
        .filter_map(|part| part.get("functionCall")?.get("name")?.as_str());
    from_meta
        .chain(from_parts)
        .filter(|name| !name.is_empty())
        .collect()
}

/// Text the client saw for a shadow turn: the `text` of parts that are not
/// thoughts and carry no `functionCall`.
fn shadow_turn_visible_text(turn: &GeminiAssistantTurn) -> String {
    shadow_turn_parts(turn)
        .iter()
        .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
        .filter(|part| part.get("functionCall").is_none())
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect()
}

/// Visible text of an Anthropic assistant message: a string `content`, or the
/// concatenated `text` blocks (thinking, redacted_thinking and tool_use
/// blocks are ignored).
fn message_visible_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect(),
        _ => String::new(),
    }
}

/// Whether a shadow turn is the recorded Gemini response for an assistant
/// message, so its parts may replace the message content:
/// - a message with tool_use ids matches when every id is in the turn (text is
///   not compared);
/// - a message whose tool_use blocks carry no ids matches when a tool name
///   matches and the trimmed visible texts are equal;
/// - a text-only message matches a turn without tool calls whose trimmed
///   visible text is equal and non-empty;
/// - a message with neither text nor tool_use (thinking-only) never matches.
fn shadow_turn_matches_message(turn: &ShadowTurnKeys, message: &AssistantMessageKeys) -> bool {
    if !message.tool_use_ids.is_empty() {
        return message
            .tool_use_ids
            .iter()
            .all(|id| turn.tool_ids.contains(id.as_str()));
    }

    let message_text = message.visible_text.trim();
    if message.has_tool_use {
        let name_matches = turn.tool_names.iter().any(|name| {
            message.tool_use_names.contains(*name)
                || message.tool_use_names.contains(normalize_tool_name(name))
        });
        return name_matches && turn.visible_text.trim() == message_text;
    }

    !message_text.is_empty() && !turn.has_tool_calls && turn.visible_text.trim() == message_text
}

/// Pick the shadow turn whose recorded parts replay an assistant message, or
/// `None` to convert the client's own content. In order:
/// 1. a tool-call id match (tool name when the message has no ids) over all
///    unused turns, see [`find_matching_shadow_turn_for_assistant_message`];
/// 2. the positional candidate from the tail window, if it matches;
/// 3. the newest unused turn that matches.
///
/// Every candidate must pass [`shadow_turn_matches_message`], so a rewound
/// tail turn, an interleaved side-request turn or a same-name call with
/// another id is never substituted for the client's message.
fn select_shadow_turn_for_assistant_message(
    message: &AssistantMessageKeys,
    shadow_turns: &[ShadowTurnKeys],
    positional_index: Option<usize>,
    used_indices: &HashSet<usize>,
) -> Option<usize> {
    if let Some(index) =
        find_matching_shadow_turn_for_assistant_message(message, shadow_turns, used_indices)
    {
        return Some(index);
    }

    if let Some(index) = positional_index.filter(|index| !used_indices.contains(index)) {
        if shadow_turn_matches_message(&shadow_turns[index], message) {
            return Some(index);
        }
        log::debug!(
            "[Claude/Gemini] Positional shadow turn {index} does not match the assistant message; searching other turns"
        );
    }

    (0..shadow_turns.len())
        .rev()
        .filter(|index| !used_indices.contains(index))
        .find(|index| shadow_turn_matches_message(&shadow_turns[*index], message))
}

/// Match a tool-call message to an unused shadow turn, oldest first.
///
/// Exact tool-call ids win: with identical tool suffixes across servers (e.g.
/// `server_a:search` and `server_b:search`) a name match could pick a turn
/// whose id is wrong for this message and mis-route replay state
/// (functionCall id / thoughtSignature). Name matching is therefore used only
/// when the message carries no ids at all; a message whose ids match no turn
/// gets no name-based substitute.
fn find_matching_shadow_turn_for_assistant_message(
    message: &AssistantMessageKeys,
    shadow_turns: &[ShadowTurnKeys],
    used_indices: &HashSet<usize>,
) -> Option<usize> {
    if !message.has_tool_use {
        return None;
    }

    shadow_turns
        .iter()
        .enumerate()
        .filter(|(index, _)| !used_indices.contains(index))
        .find(|(_, turn)| shadow_turn_matches_message(turn, message))
        .map(|(index, _)| index)
}

fn extract_assistant_tool_use_keys(content: Option<&Value>) -> (HashSet<String>, HashSet<String>) {
    let mut tool_use_ids = HashSet::new();
    let mut tool_use_names = HashSet::new();
    let Some(blocks) = content.and_then(|value| value.as_array()) else {
        return (tool_use_ids, tool_use_names);
    };

    for block in blocks {
        if block.get("type").and_then(|value| value.as_str()) != Some("tool_use") {
            continue;
        }

        if let Some(id) = block
            .get("id")
            .and_then(|value| value.as_str())
            .filter(|id| !id.is_empty())
        {
            tool_use_ids.insert(id.to_string());
        }

        if let Some(name) = block
            .get("name")
            .and_then(|value| value.as_str())
            .filter(|name| !name.is_empty())
        {
            tool_use_names.insert(name.to_string());
            tool_use_names.insert(normalize_tool_name(name).to_string());
        }
    }

    (tool_use_ids, tool_use_names)
}

fn normalize_tool_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Gemini parts converted from one Anthropic message.
struct ConvertedParts {
    /// Parts in the original Anthropic block order.
    parts: Vec<Value>,
    /// `inlineData` parts extracted from `tool_result` blocks. They are placed
    /// after all `functionResponse` parts by
    /// [`push_content_with_tool_result_media`].
    tool_result_media: Vec<Value>,
}

impl ConvertedParts {
    fn parts_only(parts: Vec<Value>) -> Self {
        Self {
            parts,
            tool_result_media: Vec::new(),
        }
    }
}

fn convert_message_content_to_parts(
    content: Option<&Value>,
    role: &str,
    tool_name_by_id: &mut std::collections::HashMap<String, String>,
    thought_signature_by_id: &std::collections::HashMap<String, String>,
) -> Result<ConvertedParts, ProxyError> {
    let Some(content) = content else {
        return Ok(ConvertedParts::parts_only(Vec::new()));
    };

    if let Some(text) = content.as_str() {
        return Ok(ConvertedParts::parts_only(vec![json!({ "text": text })]));
    }

    let Some(blocks) = content.as_array() else {
        return Err(ProxyError::TransformError(
            "Anthropic message content must be a string or array".to_string(),
        ));
    };

    let mut parts = Vec::new();
    let mut tool_result_media = Vec::new();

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
            // History is re-converted on every request, so an image/document
            // Gemini cannot take inline (URL, Files API id, missing source)
            // becomes a text placeholder instead of failing every later
            // request. Text/content-source documents become text parts.
            "image" | "document" => {
                let kind = if block_type == "image" {
                    MediaKind::Image
                } else {
                    MediaKind::Document
                };
                parts.extend(convert_media_block(block, kind).into_iter().map(
                    |piece| match piece {
                        MediaPiece::InlineData(part) => part,
                        MediaPiece::Text(text) => json!({ "text": text }),
                    },
                ));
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
                if let Some(sig) = thought_signature_by_id.get(id) {
                    function_call["thoughtSignature"] = json!(sig);
                }

                parts.push(json!({ "functionCall": function_call }));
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

                let (output, media) = convert_tool_result_content(block.get("content"));
                tool_result_media.extend(media);
                let is_error = block.get("is_error").and_then(Value::as_bool) == Some(true);
                let response = if is_error {
                    json!({ "error": output })
                } else {
                    json!({ "content": output })
                };

                // See `tool_use` above: synthesized ids must not leak upstream.
                let mut function_response = json!({
                    "name": name,
                    "response": response
                });
                if !tool_use_id.is_empty() && !is_synthesized_tool_call_id(tool_use_id) {
                    function_response["id"] = json!(tool_use_id);
                }

                parts.push(json!({ "functionResponse": function_response }));
            }
            "thinking" | "redacted_thinking" => {}
            _ => {}
        }
    }

    Ok(ConvertedParts {
        parts,
        tool_result_media,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MediaKind {
    Image,
    Document,
}

impl MediaKind {
    fn label(self) -> &'static str {
        match self {
            MediaKind::Image => "image",
            MediaKind::Document => "document",
        }
    }

    fn default_mime_type(self) -> &'static str {
        match self {
            MediaKind::Image => "image/png",
            MediaKind::Document => "application/pdf",
        }
    }
}

/// One Gemini-side piece of an Anthropic `image` / `document` block.
enum MediaPiece {
    /// A base64 source as a Gemini `{"inlineData": {...}}` part.
    InlineData(Value),
    /// Document text (`text` / `content` sources) or a placeholder for a
    /// source Gemini cannot take inline.
    Text(String),
}

fn media_placeholder(kind: MediaKind, reason: &str) -> MediaPiece {
    let label = kind.label();
    log::warn!("[Gemini] {label} block omitted ({reason}); sending a text placeholder instead");
    MediaPiece::Text(format!("[{label} omitted: {reason}]"))
}

/// Convert an Anthropic `image` / `document` block for Gemini. Never fails:
/// base64 sources become `inlineData`, text and content documents become
/// text, and anything else (URL, Files API id, missing source) becomes a
/// placeholder so one such block in history cannot break every later request.
fn convert_media_block(block: &Value, kind: MediaKind) -> Vec<MediaPiece> {
    let Some(source) = block.get("source").filter(|source| !source.is_null()) else {
        return vec![media_placeholder(kind, "missing source")];
    };
    let source_type = source.get("type").and_then(Value::as_str).unwrap_or("");

    match source_type {
        "base64" | "" => {
            let Some(data) = source
                .get("data")
                .and_then(Value::as_str)
                .filter(|data| !data.is_empty())
            else {
                let reason = if source_type.is_empty() {
                    "missing source"
                } else {
                    "empty base64 data"
                };
                return vec![media_placeholder(kind, reason)];
            };
            vec![MediaPiece::InlineData(json!({
                "inlineData": {
                    "mimeType": source
                        .get("media_type")
                        .and_then(Value::as_str)
                        .unwrap_or(kind.default_mime_type()),
                    "data": data
                }
            }))]
        }
        "text" if kind == MediaKind::Document => source
            .get("data")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(|text| vec![MediaPiece::Text(text.to_string())])
            .unwrap_or_default(),
        "content" if kind == MediaKind::Document => match source.get("content") {
            Some(Value::String(text)) if !text.is_empty() => {
                vec![MediaPiece::Text(text.clone())]
            }
            Some(Value::Array(blocks)) => blocks
                .iter()
                .flat_map(
                    |inner| match inner.get("type").and_then(Value::as_str).unwrap_or("") {
                        "text" => inner
                            .get("text")
                            .and_then(Value::as_str)
                            .filter(|text| !text.is_empty())
                            .map(|text| vec![MediaPiece::Text(text.to_string())])
                            .unwrap_or_default(),
                        "image" => convert_media_block(inner, MediaKind::Image),
                        _ => Vec::new(),
                    },
                )
                .collect(),
            _ => Vec::new(),
        },
        other => vec![media_placeholder(
            kind,
            &format!("unsupported {other} source"),
        )],
    }
}

/// Convert `tool_result.content` into the `functionResponse.response` value
/// and the media parts that must travel next to it.
///
/// Text blocks are joined with `\n`; base64 images/documents become
/// `inlineData` parts (never JSON inside the response); text documents and
/// placeholders for unsupported sources are appended to the text. When only
/// media remains, the text is a short marker so the response is not empty.
fn convert_tool_result_content(content: Option<&Value>) -> (Value, Vec<Value>) {
    let blocks = match content {
        None | Some(Value::Null) => return (json!(""), Vec::new()),
        Some(Value::String(text)) => return (json!(text), Vec::new()),
        Some(Value::Array(blocks)) => blocks,
        Some(other) => return (other.clone(), Vec::new()),
    };

    let mut texts: Vec<String> = Vec::new();
    let mut media = Vec::new();
    let mut other_blocks = Vec::new();
    for block in blocks {
        let pieces = match block.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    texts.push(text.to_string());
                }
                continue;
            }
            "image" => convert_media_block(block, MediaKind::Image),
            "document" => convert_media_block(block, MediaKind::Document),
            _ => {
                other_blocks.push(block);
                continue;
            }
        };
        for piece in pieces {
            match piece {
                MediaPiece::InlineData(part) => media.push(part),
                MediaPiece::Text(text) => texts.push(text),
            }
        }
    }

    let text = if !texts.is_empty() {
        texts.join("\n")
    } else if !media.is_empty() {
        "[see attached media]".to_string()
    } else if !other_blocks.is_empty() {
        // Unknown block types carry no media; keep them visible as JSON text
        // rather than dropping the whole tool output.
        serde_json::to_string(&other_blocks).unwrap_or_default()
    } else {
        String::new()
    };

    (json!(text), media)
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
/// object. Used by both the streaming SSE converter and the non-streaming
/// transform path so the two emit identical shapes.
pub(crate) fn build_anthropic_usage(usage: Option<&Value>) -> Value {
    let Some(usage) = usage else {
        return json!({
            "input_tokens": 0,
            "output_tokens": 0
        });
    };

    let prompt_tokens = usage
        .get("promptTokenCount")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    let total_tokens = usage
        .get("totalTokenCount")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    let cached_tokens = usage
        .get("cachedContentTokenCount")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    // Gemini 的 promptTokenCount 含缓存命中（cachedContentTokenCount）；而 Anthropic
    // 语义下 input_tokens 必须是不含 cache 的 fresh input、cache_read 单列。本路径转成
    // Anthropic 后以 app_type=claude 记账，calculator 对 claude 设 input_includes_cache_read
    // =false 不再从 input 扣 cache，因此这里必须先扣减，否则缓存 token 会被双重计费
    // （一次按完整 input 价、一次按 cache_read 价）。output 仍按 total-prompt 计算
    // （prompt 是总输入，扣减只作用于 input/cache 的拆分，不影响 output）。
    let input_tokens = prompt_tokens.saturating_sub(cached_tokens);
    let output_tokens = total_tokens.saturating_sub(prompt_tokens);

    let mut result = json!({
        "input_tokens": input_tokens,
        "output_tokens": output_tokens
    });

    if cached_tokens > 0 {
        result["cache_read_input_tokens"] = json!(cached_tokens);
    }

    result
}

/// Gemini finish reasons that stop a turn because of a failed tool call (or a
/// missing thought signature for one). They usually arrive with no parts, so
/// the converters surface them as a visible notice instead of an empty turn.
const GEMINI_NOTICE_FINISH_REASONS: [&str; 4] = [
    "MALFORMED_FUNCTION_CALL",
    "UNEXPECTED_TOOL_CALL",
    "TOO_MANY_TOOL_CALLS",
    "MISSING_THOUGHT_SIGNATURE",
];

/// Map a Gemini `finishReason` to an Anthropic `stop_reason`.
///
/// Shared by the streaming and non-streaming converters so both report the
/// same reason for the same response. `blocked` (a `promptFeedback` block)
/// always wins. Everything that is neither a token limit nor a safety stop
/// (`STOP`, `FINISH_REASON_UNSPECIFIED`, tool-call failures, `OTHER`, unknown
/// values and a missing reason) ends as `tool_use` when the turn carries tool
/// calls, else `end_turn`. The streaming caller applies its own EOF rule (a
/// missing reason without tool calls is a truncation) before delegating here,
/// but only for a real SSE stream: a complete JSON body replayed for a
/// streaming request is mapped here directly, like a non-stream body.
pub(crate) fn map_gemini_finish_reason(
    reason: Option<&str>,
    has_tool_use: bool,
    blocked: bool,
) -> &'static str {
    if blocked {
        return "refusal";
    }

    match reason {
        Some("MAX_TOKENS") => "max_tokens",
        Some(
            "SAFETY"
            | "RECITATION"
            | "SPII"
            | "BLOCKLIST"
            | "PROHIBITED_CONTENT"
            | "IMAGE_SAFETY"
            | "IMAGE_PROHIBITED_CONTENT"
            | "IMAGE_RECITATION",
        ) => "refusal",
        other => {
            let mapped = if has_tool_use { "tool_use" } else { "end_turn" };
            match other {
                None | Some("STOP") | Some("FINISH_REASON_UNSPECIFIED") => {}
                Some(reason) if GEMINI_NOTICE_FINISH_REASONS.contains(&reason) => {
                    log::warn!("[Claude/Gemini] Gemini stopped with finishReason `{reason}`, using {mapped}");
                }
                Some(other) => {
                    log::warn!(
                        "[Claude/Gemini] Unknown Gemini finishReason `{other}`, using {mapped}"
                    );
                }
            }
            mapped
        }
    }
}

/// Visible notice for a turn that Gemini stopped because of a tool-call
/// failure (`MALFORMED_FUNCTION_CALL`, `UNEXPECTED_TOOL_CALL`,
/// `TOO_MANY_TOOL_CALLS`, `MISSING_THOUGHT_SIGNATURE`).
///
/// Returns `"[Gemini stopped: <REASON>]"`, followed by the optional
/// `finishMessage`. The converters use it only when the response has no other
/// visible content, so the client sees why the turn ended instead of an empty
/// `end_turn` message.
pub(crate) fn gemini_finish_notice(
    reason: Option<&str>,
    finish_message: Option<&str>,
) -> Option<String> {
    let reason = reason.filter(|reason| GEMINI_NOTICE_FINISH_REASONS.contains(reason))?;
    let mut notice = format!("[Gemini stopped: {reason}]");
    if let Some(message) = finish_message
        .map(str::trim)
        .filter(|message| !message.is_empty())
    {
        notice.push(' ');
        notice.push_str(message);
    }
    Some(notice)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    const BILLING_HEADER: &str =
        "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;";

    fn system_instruction_text(input: Value) -> Value {
        let result = anthropic_to_gemini_with_shadow(input, None, None, None).unwrap();
        result["systemInstruction"]["parts"][0]["text"].clone()
    }

    #[test]
    fn strips_leading_billing_header_from_system_string() {
        let text = system_instruction_text(json!({
            "model": "gemini-2.5-pro",
            "system": format!("{BILLING_HEADER}\n\nYou are a helpful assistant."),
            "messages": [{ "role": "user", "content": "Hello" }]
        }));

        assert_eq!(text, "You are a helpful assistant.");
    }

    #[test]
    fn strips_billing_header_from_system_array_parts() {
        let input = json!({
            "model": "gemini-2.5-pro",
            "system": [
                { "type": "text", "text": format!("{BILLING_HEADER}\n") },
                { "type": "text", "text": "Stable prompt" },
                { "type": "text", "text": format!("{BILLING_HEADER}\n\nStable prompt part 2") }
            ],
            "messages": [{ "role": "user", "content": "Hello" }]
        });
        let result = anthropic_to_gemini_with_shadow(input, None, None, None).unwrap();

        assert_eq!(
            result["systemInstruction"]["parts"][0]["text"],
            "Stable prompt\n\nStable prompt part 2"
        );
        assert!(!result.to_string().contains("x-anthropic-billing-header"));
    }

    #[test]
    fn strips_billing_header_only_system_string_drops_system_instruction() {
        let result = anthropic_to_gemini_with_shadow(
            json!({
                "model": "gemini-2.5-pro",
                "system": BILLING_HEADER,
                "messages": [{ "role": "user", "content": "Hello" }]
            }),
            None,
            None,
            None,
        )
        .unwrap();

        assert!(result.get("systemInstruction").is_none());
    }

    #[test]
    fn keeps_non_leading_billing_header_text() {
        let text = system_instruction_text(json!({
            "model": "gemini-2.5-pro",
            "system": "Keep this literal:\nx-anthropic-billing-header: example",
            "messages": [{ "role": "user", "content": "Hello" }]
        }));

        assert_eq!(
            text,
            "Keep this literal:\nx-anthropic-billing-header: example"
        );
    }

    #[test]
    fn strips_billing_header_with_crlf() {
        let text = system_instruction_text(json!({
            "model": "gemini-2.5-pro",
            "system": [
                { "type": "text", "text": format!("{BILLING_HEADER}\r\n\r\nYou are a helpful assistant.") }
            ],
            "messages": [{ "role": "user", "content": "Hello" }]
        }));

        assert_eq!(text, "You are a helpful assistant.");
    }

    #[test]
    fn does_not_strip_role_system_messages() {
        let message_system = format!("{BILLING_HEADER}\nMessage system.");
        let text = system_instruction_text(json!({
            "model": "gemini-2.5-pro",
            "system": format!("{BILLING_HEADER}\nTop level system."),
            "messages": [
                { "role": "system", "content": message_system.clone() },
                {
                    "role": "system",
                    "content": [{ "type": "text", "text": message_system.clone() }]
                },
                { "role": "user", "content": "Hello" }
            ]
        }));

        assert_eq!(
            text,
            format!("Top level system.\n\n{message_system}\n\n{message_system}")
        );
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

    // ------------------------------------------------------------------
    // tool_result media / is_error and non-base64 media sources
    // ------------------------------------------------------------------

    const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    fn base64_image_block() -> Value {
        json!({
            "type": "image",
            "source": { "type": "base64", "media_type": "image/png", "data": PNG_B64 }
        })
    }

    /// An assistant turn calling `Screenshot` once per id, followed by the
    /// given user content (the tool results).
    fn tool_round_trip(ids: &[&str], user_content: Value) -> Value {
        let tool_uses: Vec<Value> = ids
            .iter()
            .map(|id| json!({ "type": "tool_use", "id": id, "name": "Screenshot", "input": {} }))
            .collect();
        json!({
            "model": "gemini-2.5-pro",
            "messages": [
                { "role": "user", "content": "Take screenshots" },
                { "role": "assistant", "content": tool_uses },
                { "role": "user", "content": user_content }
            ]
        })
    }

    fn tool_result_turn(input: Value) -> Vec<Value> {
        let result = anthropic_to_gemini(input).unwrap();
        result["contents"][2]["parts"].as_array().unwrap().clone()
    }

    #[test]
    fn tool_result_image_becomes_inline_data_part() {
        let parts = tool_result_turn(tool_round_trip(
            &["call_1"],
            json!([{ "type": "tool_result", "tool_use_id": "call_1", "content": [base64_image_block()] }]),
        ));

        assert_eq!(parts.len(), 2, "parts: {parts:?}");
        let response = &parts[0]["functionResponse"]["response"];
        assert_eq!(parts[0]["functionResponse"]["name"], "Screenshot");
        assert_eq!(response, &json!({ "content": "[see attached media]" }));
        assert!(
            !response.to_string().contains(PNG_B64),
            "base64 must never be embedded in functionResponse.response"
        );
        assert_eq!(parts[1]["inlineData"]["mimeType"], "image/png");
        assert_eq!(parts[1]["inlineData"]["data"], PNG_B64);
    }

    #[test]
    fn tool_result_mixed_text_and_image_keeps_both() {
        let parts = tool_result_turn(tool_round_trip(
            &["call_1"],
            json!([{
                "type": "tool_result",
                "tool_use_id": "call_1",
                "content": [
                    { "type": "text", "text": "Captured window" },
                    base64_image_block(),
                    { "type": "text", "text": "1280x720" },
                    {
                        "type": "document",
                        "source": { "type": "base64", "media_type": "application/pdf", "data": "JVBERi0xLjQK" }
                    }
                ]
            }]),
        ));

        assert_eq!(parts.len(), 3, "parts: {parts:?}");
        assert_eq!(
            parts[0]["functionResponse"]["response"],
            json!({ "content": "Captured window\n1280x720" })
        );
        assert_eq!(parts[1]["inlineData"]["data"], PNG_B64);
        assert_eq!(parts[2]["inlineData"]["mimeType"], "application/pdf");
        assert_eq!(parts[2]["inlineData"]["data"], "JVBERi0xLjQK");
    }

    #[test]
    fn tool_result_is_error_maps_to_response_error() {
        let parts = tool_result_turn(tool_round_trip(
            &["call_1", "call_2"],
            json!([
                {
                    "type": "tool_result",
                    "tool_use_id": "call_1",
                    "is_error": true,
                    "content": "Permission denied"
                },
                {
                    "type": "tool_result",
                    "tool_use_id": "call_2",
                    "is_error": true,
                    "content": [{ "type": "text", "text": "Timed out" }]
                }
            ]),
        ));

        assert_eq!(
            parts[0]["functionResponse"]["response"],
            json!({ "error": "Permission denied" })
        );
        assert_eq!(
            parts[1]["functionResponse"]["response"],
            json!({ "error": "Timed out" })
        );
    }

    #[test]
    fn tool_result_success_keeps_content_key_and_string_bytes() {
        let parts = tool_result_turn(tool_round_trip(
            &["call_1", "call_2"],
            json!([
                { "type": "tool_result", "tool_use_id": "call_1", "is_error": false, "content": "ok" },
                {
                    "type": "tool_result",
                    "tool_use_id": "call_2",
                    "content": [{ "type": "text", "text": "a" }, { "type": "text", "text": "b" }]
                }
            ]),
        ));

        assert_eq!(
            parts[0]["functionResponse"]["response"],
            json!({ "content": "ok" })
        );
        assert_eq!(
            parts[1]["functionResponse"]["response"],
            json!({ "content": "a\nb" })
        );
    }

    #[test]
    fn parallel_tool_results_put_function_responses_before_media() {
        let parts = tool_result_turn(tool_round_trip(
            &["call_1", "call_2"],
            json!([
                { "type": "tool_result", "tool_use_id": "call_1", "content": [base64_image_block()] },
                {
                    "type": "tool_result",
                    "tool_use_id": "call_2",
                    "content": [
                        { "type": "text", "text": "second" },
                        {
                            "type": "image",
                            "source": { "type": "base64", "media_type": "image/jpeg", "data": "/9j/4AAQ" }
                        }
                    ]
                },
                { "type": "text", "text": "Both screenshots are attached." }
            ]),
        ));

        let kinds: Vec<&str> = parts
            .iter()
            .map(|part| {
                if part.get("functionResponse").is_some() {
                    "functionResponse"
                } else if part.get("inlineData").is_some() {
                    "inlineData"
                } else {
                    "text"
                }
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                "functionResponse",
                "functionResponse",
                "text",
                "inlineData",
                "inlineData"
            ]
        );
        assert_eq!(parts[0]["functionResponse"]["id"], "call_1");
        assert_eq!(parts[1]["functionResponse"]["id"], "call_2");
        assert_eq!(parts[3]["inlineData"]["mimeType"], "image/png");
        assert_eq!(parts[4]["inlineData"]["mimeType"], "image/jpeg");
    }

    #[test]
    fn url_image_in_history_does_not_fail_request() {
        let input = json!({
            "model": "gemini-2.5-pro",
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "Look at these" },
                        { "type": "image", "source": { "type": "url", "url": "https://example.com/a.png" } },
                        { "type": "document", "source": { "type": "url", "url": "https://example.com/a.pdf" } },
                        { "type": "image", "source": { "type": "file", "file_id": "file_123" } },
                        { "type": "image" }
                    ]
                },
                { "role": "assistant", "content": "I cannot open links." },
                { "role": "user", "content": "OK" }
            ]
        });

        let result = anthropic_to_gemini(input).expect("non-base64 sources must not fail");
        let parts = result["contents"][0]["parts"].as_array().unwrap();
        let texts: Vec<&str> = parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect();
        assert_eq!(
            texts,
            vec![
                "Look at these",
                "[image omitted: unsupported url source]",
                "[document omitted: unsupported url source]",
                "[image omitted: unsupported file source]",
                "[image omitted: missing source]"
            ]
        );
        assert!(parts.iter().all(|part| part.get("inlineData").is_none()));
        assert_eq!(result["contents"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn text_document_in_history_becomes_text_part() {
        let input = json!({
            "model": "gemini-2.5-pro",
            "messages": [{
                "role": "user",
                "content": [
                    {
                        "type": "document",
                        "source": { "type": "text", "media_type": "text/plain", "data": "Plain document body" }
                    },
                    {
                        "type": "document",
                        "source": {
                            "type": "content",
                            "content": [
                                { "type": "text", "text": "Chunk one" },
                                { "type": "text", "text": "Chunk two" }
                            ]
                        }
                    },
                    {
                        "type": "document",
                        "source": { "type": "content", "content": "Inline content string" }
                    },
                    {
                        "type": "document",
                        "source": { "type": "base64", "media_type": "application/pdf", "data": "JVBERi0xLjQK" }
                    }
                ]
            }]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let parts = result["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts[0], json!({ "text": "Plain document body" }));
        assert_eq!(parts[1], json!({ "text": "Chunk one" }));
        assert_eq!(parts[2], json!({ "text": "Chunk two" }));
        assert_eq!(parts[3], json!({ "text": "Inline content string" }));
        assert_eq!(parts[4]["inlineData"]["mimeType"], "application/pdf");
        assert_eq!(parts.len(), 5);
    }

    #[test]
    fn tool_result_text_document_and_url_image_are_appended_to_text() {
        let parts = tool_result_turn(tool_round_trip(
            &["call_1"],
            json!([{
                "type": "tool_result",
                "tool_use_id": "call_1",
                "content": [
                    { "type": "text", "text": "Fetched" },
                    {
                        "type": "document",
                        "source": { "type": "text", "media_type": "text/plain", "data": "Doc body" }
                    },
                    { "type": "image", "source": { "type": "url", "url": "https://example.com/a.png" } }
                ]
            }]),
        ));

        assert_eq!(parts.len(), 1, "parts: {parts:?}");
        assert_eq!(
            parts[0]["functionResponse"]["response"],
            json!({ "content": "Fetched\nDoc body\n[image omitted: unsupported url source]" })
        );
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
    fn mcp_tool_with_integer_enum_builds_json_schema_declaration() {
        // FastMCP / pydantic schema: no additionalProperties, `Literal[1, 2, 3]`
        // and `Optional[Literal["asc", "desc"]]`.
        let input_schema = json!({
            "type": "object",
            "properties": {
                "level": { "type": "integer", "enum": [1, 2, 3], "title": "Level" },
                "order": { "enum": ["asc", "desc", null], "default": null, "title": "Order" }
            },
            "required": ["level"],
            "title": "set_levelArguments"
        });
        let input = json!({
            "tools": [{
                "name": "mcp__levels__set_level",
                "description": "Set level",
                "input_schema": input_schema.clone()
            }]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let declaration = &result["tools"][0]["functionDeclarations"][0];

        assert_eq!(declaration["name"], "mcp__levels__set_level");
        assert!(declaration.get("parameters").is_none());
        assert_eq!(declaration["parametersJsonSchema"], input_schema);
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
        // Record 3 shadow turns (assistant messages 0, 1, 2). The signature
        // lives only in the recorded parts (no tool-call metadata), so it can
        // only reach the request through shadow replay, not through the
        // client-content fallback.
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
                        },
                        "thoughtSignature": format!("sig-{i}")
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
            result["contents"][0]["parts"][0]["thoughtSignature"],
            "sig-1"
        );
        assert_eq!(
            result["contents"][2]["parts"][0]["functionCall"]["name"],
            "tool_2"
        );
        assert_eq!(
            result["contents"][2]["parts"][0]["thoughtSignature"],
            "sig-2"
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

        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "Bash"
        );
        assert_eq!(
            result["contents"][0]["parts"][0]["thoughtSignature"],
            "sig-tool-1"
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

    /// When the incoming tool_use carries no id (or only empty-string ids),
    /// the layered matcher must still fall back to name-based matching so
    /// that shadow replay keeps working for providers that omit ids.
    #[test]
    fn shadow_replay_falls_back_to_name_when_ids_absent() {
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

        // id is an empty string; extract_assistant_tool_use_keys filters it
        // out, so tool_use_ids is empty and matching must go through names.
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
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "lookup"
        );
        assert_eq!(
            result["contents"][0]["parts"][0]["thoughtSignature"],
            "sig-lookup"
        );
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

    // ------------------------------------------------------------------
    // Finish reasons and tool-call failure notices (PROXYXFORM-12).
    // ------------------------------------------------------------------

    /// Run one Gemini response through the streaming converter (as a single
    /// SSE chunk) and return the parsed Anthropic events.
    fn stream_events_for(response: &Value) -> Vec<(Option<String>, Value)> {
        use futures::StreamExt;

        let chunk = format!("data: {}\n\n", serde_json::to_string(response).unwrap());
        let stream = futures::stream::iter(vec![Ok::<bytes::Bytes, std::io::Error>(
            bytes::Bytes::from(chunk),
        )]);
        let converted = super::super::streaming_gemini::create_anthropic_sse_stream_from_gemini(
            stream, None, None, None, None,
        );
        let output = futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<String>()
        });
        super::super::anthropic_sse_contract::assert_anthropic_sse_contract(&output);
        super::super::anthropic_sse_contract::parse_anthropic_sse(&output)
    }

    fn stream_stop_reason(response: &Value) -> String {
        stream_events_for(response)
            .into_iter()
            .find(|(name, _)| name.as_deref() == Some("message_delta"))
            .and_then(|(_, data)| data["delta"]["stop_reason"].as_str().map(String::from))
            .expect("stream must end with a message_delta")
    }

    fn gemini_response(finish_reason: Option<&str>, parts: Value) -> Value {
        let mut candidate = json!({ "content": { "role": "model", "parts": parts } });
        if let Some(reason) = finish_reason {
            candidate["finishReason"] = json!(reason);
        }
        json!({
            "responseId": "resp_fr",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [candidate],
            "usageMetadata": { "promptTokenCount": 3, "totalTokenCount": 5 }
        })
    }

    fn text_parts() -> Value {
        json!([{ "text": "Answer" }])
    }

    fn tool_parts() -> Value {
        json!([{
            "functionCall": { "id": "call_fr", "name": "get_weather", "args": { "city": "Tokyo" } }
        }])
    }

    #[test]
    fn finish_reason_table_matches_between_paths() {
        // (finishReason, has tool call, expected stop_reason) on both paths.
        let table: &[(&str, bool, &str)] = &[
            ("STOP", false, "end_turn"),
            ("STOP", true, "tool_use"),
            ("FINISH_REASON_UNSPECIFIED", false, "end_turn"),
            ("FINISH_REASON_UNSPECIFIED", true, "tool_use"),
            ("MAX_TOKENS", false, "max_tokens"),
            ("MAX_TOKENS", true, "max_tokens"),
            ("SAFETY", false, "refusal"),
            ("SAFETY", true, "refusal"),
            ("RECITATION", false, "refusal"),
            ("SPII", false, "refusal"),
            ("BLOCKLIST", false, "refusal"),
            ("PROHIBITED_CONTENT", false, "refusal"),
            ("IMAGE_SAFETY", false, "refusal"),
            ("IMAGE_PROHIBITED_CONTENT", false, "refusal"),
            ("IMAGE_RECITATION", false, "refusal"),
            ("MALFORMED_FUNCTION_CALL", false, "end_turn"),
            ("MALFORMED_FUNCTION_CALL", true, "tool_use"),
            ("UNEXPECTED_TOOL_CALL", false, "end_turn"),
            ("TOO_MANY_TOOL_CALLS", false, "end_turn"),
            ("MISSING_THOUGHT_SIGNATURE", false, "end_turn"),
            ("OTHER", false, "end_turn"),
            ("OTHER", true, "tool_use"),
            ("SOME_FUTURE_REASON", false, "end_turn"),
            ("SOME_FUTURE_REASON", true, "tool_use"),
        ];

        for (reason, has_tool, expected) in table {
            let parts = if *has_tool {
                tool_parts()
            } else {
                text_parts()
            };
            let response = gemini_response(Some(reason), parts);

            let non_stream = gemini_to_anthropic(response.clone()).unwrap();
            assert_eq!(
                non_stream["stop_reason"], *expected,
                "non-stream: reason={reason} tool={has_tool}"
            );
            assert_eq!(
                stream_stop_reason(&response),
                *expected,
                "stream: reason={reason} tool={has_tool}"
            );
        }

        // A missing finishReason with a tool call is `tool_use` on both paths.
        let response = gemini_response(None, tool_parts());
        assert_eq!(
            gemini_to_anthropic(response.clone()).unwrap()["stop_reason"],
            "tool_use"
        );
        assert_eq!(stream_stop_reason(&response), "tool_use");

        // Without tool calls the paths differ on purpose: a complete
        // non-stream body without a reason ends normally, while a real SSE
        // stream that hits EOF before any finishReason was cut off. (A
        // complete JSON body replayed for a streaming request ends normally
        // too; see `json_body_without_finish_reason_ends_like_non_stream`.)
        let response = gemini_response(None, text_parts());
        assert_eq!(
            gemini_to_anthropic(response.clone()).unwrap()["stop_reason"],
            "end_turn"
        );
        assert_eq!(stream_stop_reason(&response), "max_tokens");
    }

    #[test]
    fn malformed_function_call_is_surfaced_as_text() {
        let response = json!({
            "responseId": "resp_mal",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "MALFORMED_FUNCTION_CALL",
                "finishMessage": "Malformed function call: print(default_api.Bash(command=",
                "content": { "role": "model", "parts": [] }
            }],
            "usageMetadata": { "promptTokenCount": 3, "totalTokenCount": 3 }
        });

        let result = gemini_to_anthropic(response).unwrap();
        let content = result["content"].as_array().unwrap();
        assert_eq!(content.len(), 1, "exactly one visible block: {content:?}");
        assert_eq!(content[0]["type"], "text");
        assert_eq!(
            content[0]["text"],
            "[Gemini stopped: MALFORMED_FUNCTION_CALL] Malformed function call: print(default_api.Bash(command="
        );
        assert_eq!(result["stop_reason"], "end_turn");
        // Usage is unchanged by the notice.
        assert_eq!(result["usage"]["input_tokens"], 3);
        assert_eq!(result["usage"]["output_tokens"], 0);
    }

    #[test]
    fn malformed_without_content_records_notice_shadow() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let response = json!({
            "responseId": "resp_mal_shadow",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{ "finishReason": "MALFORMED_FUNCTION_CALL" }]
        });

        let result =
            gemini_to_anthropic_with_shadow(response, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        assert_eq!(
            result["content"][0]["text"],
            "[Gemini stopped: MALFORMED_FUNCTION_CALL]"
        );

        let shadow = store
            .latest_assistant_content("prov", "sess")
            .expect("a notice turn without candidate content must still be recorded");
        assert_eq!(
            shadow,
            json!({
                "role": "model",
                "parts": [{ "text": "[Gemini stopped: MALFORMED_FUNCTION_CALL]" }]
            })
        );
        assert!(store.latest_tool_calls("prov", "sess").unwrap().is_empty());
    }

    #[test]
    fn notice_without_finish_message() {
        assert_eq!(
            gemini_finish_notice(Some("TOO_MANY_TOOL_CALLS"), None).as_deref(),
            Some("[Gemini stopped: TOO_MANY_TOOL_CALLS]")
        );
        assert_eq!(
            gemini_finish_notice(Some("UNEXPECTED_TOOL_CALL"), Some("  ")).as_deref(),
            Some("[Gemini stopped: UNEXPECTED_TOOL_CALL]")
        );
        assert_eq!(
            gemini_finish_notice(Some("MISSING_THOUGHT_SIGNATURE"), Some("sig missing")).as_deref(),
            Some("[Gemini stopped: MISSING_THOUGHT_SIGNATURE] sig missing")
        );
        for reason in [
            None,
            Some("STOP"),
            Some("OTHER"),
            Some("SAFETY"),
            Some("MAX_TOKENS"),
        ] {
            assert_eq!(
                gemini_finish_notice(reason, Some("msg")),
                None,
                "{reason:?}"
            );
        }

        // End to end: no parts at all and no finishMessage.
        let response = json!({
            "candidates": [{
                "finishReason": "UNEXPECTED_TOOL_CALL",
                "content": { "role": "model" }
            }]
        });
        let result = gemini_to_anthropic(response).unwrap();
        assert_eq!(
            result["content"],
            json!([{ "type": "text", "text": "[Gemini stopped: UNEXPECTED_TOOL_CALL]" }])
        );
        assert_eq!(result["stop_reason"], "end_turn");
    }

    #[test]
    fn notice_not_added_when_turn_has_visible_content() {
        let response = gemini_response(Some("MALFORMED_FUNCTION_CALL"), text_parts());
        let result = gemini_to_anthropic(response).unwrap();
        assert_eq!(
            result["content"],
            json!([{ "type": "text", "text": "Answer" }])
        );
    }

    #[test]
    fn unknown_reason_with_tool_call_is_tool_use() {
        let response = gemini_response(Some("OTHER"), tool_parts());
        let result = gemini_to_anthropic(response).unwrap();
        assert_eq!(result["stop_reason"], "tool_use");
        assert_eq!(result["content"][0]["type"], "tool_use");

        assert_eq!(
            map_gemini_finish_reason(Some("BRAND_NEW_REASON"), true, false),
            "tool_use"
        );
        assert_eq!(
            map_gemini_finish_reason(Some("BRAND_NEW_REASON"), false, false),
            "end_turn"
        );
        assert_eq!(map_gemini_finish_reason(None, false, false), "end_turn");
        assert_eq!(
            map_gemini_finish_reason(Some("STOP"), true, true),
            "refusal"
        );
    }

    #[test]
    fn image_safety_maps_to_refusal() {
        for reason in [
            "IMAGE_SAFETY",
            "IMAGE_PROHIBITED_CONTENT",
            "IMAGE_RECITATION",
        ] {
            let response = gemini_response(Some(reason), json!([]));
            let result = gemini_to_anthropic(response.clone()).unwrap();
            assert_eq!(result["stop_reason"], "refusal", "{reason}");
            assert_eq!(stream_stop_reason(&response), "refusal", "{reason}");
        }
    }

    // ------------------------------------------------------------------
    // Validated shadow-turn matching (PROXYXFORM-21).
    // ------------------------------------------------------------------

    fn record_text_turn(store: &GeminiShadowStore, text: &str, signature: &str) {
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({ "parts": [{ "text": text, "thoughtSignature": signature }] }),
            vec![],
        );
    }

    fn convert_with_shadow(store: &GeminiShadowStore, messages: Value) -> Value {
        anthropic_to_gemini_with_shadow(
            json!({ "messages": messages }),
            Some(store),
            Some("prov"),
            Some("sess"),
        )
        .unwrap()
    }

    #[test]
    fn shadow_replay_ignores_rewound_tail_turns() {
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "A", "sig-a");
        record_text_turn(&store, "B", "sig-b");
        record_text_turn(&store, "C", "sig-c");

        // The user rewound to after turn 1: tail alignment alone would pick C.
        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                { "role": "assistant", "content": [{ "type": "text", "text": "A" }] },
                { "role": "user", "content": "q2 (edited)" }
            ]),
        );

        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "A", "thoughtSignature": "sig-a" }])
        );
        let serialized = result.to_string();
        assert!(!serialized.contains("\"C\""), "{serialized}");
        assert!(!serialized.contains("sig-c"), "{serialized}");
    }

    #[test]
    fn shadow_replay_skips_interleaved_side_request_turn() {
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "A", "sig-a");
        record_text_turn(&store, "summary", "sig-x");
        record_text_turn(&store, "B", "sig-b");

        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                { "role": "assistant", "content": "A" },
                { "role": "user", "content": "q2" },
                { "role": "assistant", "content": [{ "type": "text", "text": "B" }] },
                { "role": "user", "content": "q3" }
            ]),
        );

        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "A", "thoughtSignature": "sig-a" }])
        );
        assert_eq!(
            result["contents"][3]["parts"],
            json!([{ "text": "B", "thoughtSignature": "sig-b" }])
        );
        assert!(!result.to_string().contains("summary"));
    }

    #[test]
    fn shadow_replay_rejects_name_match_when_ids_differ() {
        let store = GeminiShadowStore::with_limits(8, 8);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": { "id": "call_1", "name": "Bash", "args": { "command": "ls" } },
                    "thoughtSignature": "sig-1"
                }]
            }),
            vec![GeminiToolCallMeta::new(
                Some("call_1"),
                "Bash",
                json!({ "command": "ls" }),
                Some("sig-1"),
            )],
        );

        let result = convert_with_shadow(
            &store,
            json!([
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_9", "name": "Bash", "input": { "command": "pwd" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [{ "type": "tool_result", "tool_use_id": "call_9", "content": "/" }]
                }
            ]),
        );

        // The client's own call is sent, not the recorded call_1.
        let function_call = &result["contents"][0]["parts"][0]["functionCall"];
        assert_eq!(function_call["id"], "call_9");
        assert_eq!(function_call["args"], json!({ "command": "pwd" }));
        assert!(!result.to_string().contains("sig-1"));
    }

    #[test]
    fn shadow_replay_text_mismatch_uses_client_content() {
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "Original answer", "sig-orig");

        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                { "role": "assistant", "content": [{ "type": "text", "text": "Edited answer" }] },
                { "role": "user", "content": "q2" }
            ]),
        );

        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "Edited answer" }])
        );
        assert!(!result.to_string().contains("sig-orig"));
    }

    #[test]
    fn shadow_replay_text_only_message_never_takes_tool_turn() {
        let store = GeminiShadowStore::with_limits(8, 8);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [
                    { "text": "Running it" },
                    { "functionCall": { "id": "call_1", "name": "Bash", "args": {} } }
                ]
            }),
            vec![],
        );

        // Positionally the tool-call turn lines up with this text-only
        // message; replaying it would send a functionCall without a response.
        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                { "role": "assistant", "content": [{ "type": "text", "text": "Running it" }] },
                { "role": "user", "content": "q2" }
            ]),
        );

        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "Running it" }])
        );
        assert!(!result.to_string().contains("functionCall"));
    }

    #[test]
    fn shadow_replay_matches_after_trailing_whitespace_difference() {
        let store = GeminiShadowStore::with_limits(8, 8);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [
                    { "text": "thinking...", "thought": true },
                    { "text": "Done.\n", "thoughtSignature": "sig-done" }
                ]
            }),
            vec![],
        );

        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "thinking", "thinking": "client-side thinking", "signature": "x" },
                        { "type": "text", "text": "Done." }
                    ]
                },
                { "role": "user", "content": "q2" }
            ]),
        );

        assert_eq!(
            result["contents"][1]["parts"][1]["thoughtSignature"],
            "sig-done"
        );
    }

    #[test]
    fn shadow_ids_read_from_function_call_parts() {
        let store = GeminiShadowStore::with_limits(8, 8);
        // No tool-call metadata: the id is only in the functionCall part.
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": { "id": "call_p", "name": "Read", "args": { "path": "a" } },
                    "thoughtSignature": "sig-p"
                }]
            }),
            vec![],
        );
        // A newer side-request turn takes the positional slot.
        record_text_turn(&store, "side request", "sig-side");

        let result = convert_with_shadow(
            &store,
            json!([
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_p", "name": "Read", "input": { "path": "a" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [{ "type": "tool_result", "tool_use_id": "call_p", "content": "ok" }]
                }
            ]),
        );

        assert_eq!(
            result["contents"][0]["parts"][0]["thoughtSignature"],
            "sig-p"
        );
        assert!(!result.to_string().contains("side request"));
    }

    #[test]
    fn shadow_replay_thinking_only_message_never_matches() {
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "", "sig-empty");

        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                {
                    "role": "assistant",
                    "content": [{ "type": "thinking", "thinking": "hmm", "signature": "x" }]
                },
                { "role": "user", "content": "q2" }
            ]),
        );

        assert_eq!(result["contents"][1]["parts"], json!([]));
        assert!(!result.to_string().contains("sig-empty"));
    }

    #[test]
    fn shadow_replay_matches_recorded_notice_turn() {
        // A MALFORMED_FUNCTION_CALL turn is recorded with its notice text, so
        // the client's copy of the notice replays the recorded turn.
        let store = GeminiShadowStore::with_limits(8, 8);
        let response = json!({
            "candidates": [{ "finishReason": "MALFORMED_FUNCTION_CALL" }]
        });
        let anthropic =
            gemini_to_anthropic_with_shadow(response, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        record_text_turn(&store, "later side request", "sig-later");

        let result = convert_with_shadow(
            &store,
            json!([
                { "role": "user", "content": "q1" },
                { "role": "assistant", "content": anthropic["content"].clone() },
                { "role": "user", "content": "q2" }
            ]),
        );

        assert_eq!(
            result["contents"][1],
            json!({
                "role": "model",
                "parts": [{ "text": "[Gemini stopped: MALFORMED_FUNCTION_CALL]" }]
            })
        );
    }

    // ------------------------------------------------------------------
    // Anthropic thinking / effort → Gemini thinkingConfig (PROXYXFORM-26).
    // ------------------------------------------------------------------

    fn thinking_request(model: &str, extra: Value) -> Value {
        let mut body = json!({
            "model": model,
            "max_tokens": 1024,
            "messages": [{ "role": "user", "content": "hi" }]
        });
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    }

    fn converted_thinking_config(model: &str, extra: Value) -> Option<Value> {
        let result = anthropic_to_gemini(thinking_request(model, extra)).unwrap();
        result["generationConfig"].get("thinkingConfig").cloned()
    }

    fn enabled(budget: u64) -> Value {
        json!({ "thinking": { "type": "enabled", "budget_tokens": budget } })
    }

    #[test]
    fn thinking_budget_maps_to_gemini_25_flash() {
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", enabled(4096)),
            Some(json!({ "thinkingBudget": 4096 }))
        );
        // `models/` prefixes and upper case are normalized.
        assert_eq!(
            converted_thinking_config("models/Gemini-2.5-Flash", enabled(2048)),
            Some(json!({ "thinkingBudget": 2048 }))
        );
        // Flash-Lite has a higher floor.
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash-lite", enabled(100)),
            Some(json!({ "thinkingBudget": 512 }))
        );
    }

    #[test]
    fn thinking_budget_clamped_for_25_pro() {
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", enabled(64)),
            Some(json!({ "thinkingBudget": 128 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", enabled(10_000)),
            Some(json!({ "thinkingBudget": 10_000 }))
        );
    }

    #[test]
    fn large_budget_maps_to_dynamic() {
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", enabled(31_999)),
            Some(json!({ "thinkingBudget": -1 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", enabled(24_576)),
            Some(json!({ "thinkingBudget": -1 }))
        );
        // `enabled` without a budget keeps today's dynamic default.
        assert_eq!(
            converted_thinking_config(
                "gemini-2.5-flash",
                json!({ "thinking": { "type": "enabled" } })
            ),
            Some(json!({ "thinkingBudget": -1 }))
        );
    }

    #[test]
    fn thinking_disabled_sets_zero_budget_on_flash() {
        let disabled = json!({ "thinking": { "type": "disabled" } });
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", disabled.clone()),
            Some(json!({ "thinkingBudget": 0 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash-lite", disabled),
            Some(json!({ "thinkingBudget": 0 }))
        );
    }

    #[test]
    fn thinking_disabled_omitted_on_pro() {
        let disabled = json!({ "thinking": { "type": "disabled" } });
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", disabled.clone()),
            None
        );
        assert_eq!(
            converted_thinking_config("gemini-3-pro-preview", disabled.clone()),
            None
        );
        // `disabled` wins over an effort.
        let mut with_effort = disabled;
        with_effort["output_config"] = json!({ "effort": "high" });
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", with_effort),
            None
        );
    }

    #[test]
    fn effort_takes_precedence_over_budget() {
        let request = json!({
            "thinking": { "type": "enabled", "budget_tokens": 4096 },
            "output_config": { "effort": "high" }
        });
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", request),
            Some(json!({ "thinkingBudget": 24_576 }))
        );

        let effort = |value: &str| json!({ "output_config": { "effort": value } });
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash-lite", effort("low")),
            Some(json!({ "thinkingBudget": 2048 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", effort("medium")),
            Some(json!({ "thinkingBudget": 8192 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", effort("max")),
            Some(json!({ "thinkingBudget": 32_768 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", effort("max")),
            Some(json!({ "thinkingBudget": 24_576 }))
        );

        // An unknown effort falls through to the thinking budget.
        let request = json!({
            "thinking": { "type": "enabled", "budget_tokens": 4096 },
            "output_config": { "effort": "turbo" }
        });
        assert_eq!(
            converted_thinking_config("gemini-2.5-flash", request),
            Some(json!({ "thinkingBudget": 4096 }))
        );
    }

    #[test]
    fn effort_maps_to_thinking_level_on_gemini_3() {
        let effort = |value: &str| json!({ "output_config": { "effort": value } });
        assert_eq!(
            converted_thinking_config("gemini-3-pro-preview", effort("low")),
            Some(json!({ "thinkingLevel": "low" }))
        );
        for value in ["medium", "high", "max"] {
            assert_eq!(
                converted_thinking_config("gemini-3-flash-preview", effort(value)),
                Some(json!({ "thinkingLevel": "high" })),
                "{value}"
            );
        }

        // Budgets: a small one asks for low, anything else keeps the default.
        assert_eq!(
            converted_thinking_config("gemini-3-pro-preview", enabled(2048)),
            Some(json!({ "thinkingLevel": "low" }))
        );
        assert_eq!(
            converted_thinking_config("gemini-3-pro-preview", enabled(8192)),
            None
        );
        assert_eq!(
            converted_thinking_config(
                "gemini-3-pro-preview",
                json!({ "thinking": { "type": "enabled" } })
            ),
            None
        );
    }

    #[test]
    fn adaptive_thinking_uses_dynamic_budget() {
        let adaptive = json!({ "thinking": { "type": "adaptive" } });
        assert_eq!(
            converted_thinking_config("gemini-2.5-pro", adaptive.clone()),
            Some(json!({ "thinkingBudget": -1 }))
        );
        assert_eq!(
            converted_thinking_config("gemini-3-pro-preview", adaptive),
            None
        );
    }

    #[test]
    fn non_thinking_variants_get_no_thinking_config() {
        for model in [
            "gemini-2.5-flash-image",
            "gemini-2.5-flash-image-preview",
            "gemini-2.5-flash-preview-tts",
            "gemini-2.5-pro-preview-tts",
            "gemini-live-2.5-flash-preview",
            "gemini-2.5-flash-live-preview",
            "gemini-2.5-flash-native-audio-preview",
            "gemini-3-pro-image-preview",
            "gemini-embedding-001",
        ] {
            assert_eq!(
                converted_thinking_config(model, enabled(4096)),
                None,
                "{model}"
            );
        }
    }

    #[test]
    fn non_thinking_model_gets_no_thinking_config() {
        for model in [
            "gemini-2.0-flash",
            "gemini-1.5-pro",
            "gemma-3-27b-it",
            "gemini-flash-latest",
            "some-relay-model",
        ] {
            assert_eq!(
                converted_thinking_config(model, enabled(4096)),
                None,
                "{model}"
            );
            assert_eq!(
                converted_thinking_config(model, json!({ "output_config": { "effort": "low" } })),
                None,
                "{model}"
            );
        }
        // No model at all.
        let mut body = thinking_request("x", enabled(4096));
        body.as_object_mut().unwrap().remove("model");
        assert!(anthropic_to_gemini(body).unwrap()["generationConfig"]
            .get("thinkingConfig")
            .is_none());
    }

    #[test]
    fn no_thinking_leaves_generation_config_unchanged() {
        let body = json!({
            "model": "gemini-2.5-flash",
            "max_tokens": 256,
            "temperature": 0.5,
            "top_p": 0.9,
            "stop_sequences": ["END"],
            "messages": [{ "role": "user", "content": "hi" }]
        });
        let result = anthropic_to_gemini(body).unwrap();
        assert_eq!(
            serde_json::to_string(&result["generationConfig"]).unwrap(),
            r#"{"maxOutputTokens":256,"temperature":0.5,"topP":0.9,"stopSequences":["END"]}"#
        );

        // No generationConfig fields and no thinking: still no generationConfig.
        let result = anthropic_to_gemini(json!({
            "model": "gemini-2.5-flash",
            "messages": [{ "role": "user", "content": "hi" }]
        }))
        .unwrap();
        assert!(result.get("generationConfig").is_none());

        // Thinking alone creates generationConfig.
        let result = anthropic_to_gemini(json!({
            "model": "gemini-2.5-flash",
            "thinking": { "type": "disabled" },
            "messages": [{ "role": "user", "content": "hi" }]
        }))
        .unwrap();
        assert_eq!(
            result["generationConfig"],
            json!({ "thinkingConfig": { "thinkingBudget": 0 } })
        );
    }
}

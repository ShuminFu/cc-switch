//! Gemini `generateContent` codec for the bridge IR (REF-04).
//!
//! Implemented: response decode (Gemini upstream → any client; the Anthropic
//! client encodes it with `anthropic::encode_response`). The decoder also
//! records the assistant turn in the Gemini shadow store, because Gemini
//! needs the verbatim parts (thought signatures, tool-call ids) replayed on
//! the next request.

use super::ir::{ContentBlock, Response, Usage};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::bridge_common::StopReason;
use crate::proxy::providers::gemini_shadow::GeminiShadowStore;
use crate::proxy::providers::transform_gemini::{
    extract_tool_call_meta, gemini_usage_counts, rectify_tool_call_parts, synthesize_tool_call_id,
    AnthropicToolSchemaHints,
};
use serde_json::{json, Value};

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
            id,
            model,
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
        id,
        model,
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

//! Opaque reasoning transport helpers shared by the Messages ↔ Responses bridge.
//!
//! The Anthropic Messages protocol has no field for an OpenAI Responses
//! `reasoning` item. To keep stateless tool loops lossless, the complete item is
//! carried in a versioned thinking signature/redacted-thinking payload and
//! restored when the client replays the assistant message.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};

pub(crate) const OPENAI_REASONING_ITEM_PREFIX: &str = "ccswitch-openai-reasoning-v1:";

/// Id prefix of the reasoning items the Messages → Responses bridge builds from
/// Anthropic thinking. An item made from unsigned thinking carries no
/// `encrypted_content`, so its id is what marks it as bridge-owned (CCS-219).
pub(crate) const BRIDGE_REASONING_ID_PREFIX: &str = "rs_ccswitch_";

/// The id of the bridge-built reasoning item at `output_index` of a response.
pub(crate) fn bridge_reasoning_item_id(response_id: &str, output_index: usize) -> String {
    format!("{BRIDGE_REASONING_ID_PREFIX}{response_id}_{output_index}")
}

/// True for a reasoning payload that CC Switch wrapped itself (either bridge
/// direction). Such payloads only make sense to the bridge that wrote them; a
/// native upstream cannot verify them and rejects the request.
pub(crate) fn is_bridge_envelope(value: &str) -> bool {
    value.starts_with(OPENAI_REASONING_ITEM_PREFIX)
        || value.starts_with(super::transform_codex_anthropic::ANTHROPIC_THINKING_ENCRYPTED_PREFIX)
}

/// Remove Responses `input[]` reasoning items the bridge built while the
/// session ran on an Anthropic-format provider (a bridge envelope in
/// `encrypted_content`, or a bridge id on a summary-only item) before the
/// request goes to a native Responses upstream, which cannot resolve them. The
/// other items keep their order; a request without such items is left untouched.
pub(crate) fn strip_bridge_reasoning_items(body: &mut Value) -> usize {
    let Some(input) = body.get_mut("input").and_then(Value::as_array_mut) else {
        return 0;
    };
    let is_bridge_item = |item: &Value| {
        item.get("type").and_then(Value::as_str) == Some("reasoning")
            && (item
                .get("encrypted_content")
                .and_then(Value::as_str)
                .is_some_and(is_bridge_envelope)
                || item
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.starts_with(BRIDGE_REASONING_ID_PREFIX)))
    };
    let removed = input.iter().filter(|item| is_bridge_item(item)).count();
    if removed > 0 {
        input.retain(|item| !is_bridge_item(item));
        log::debug!("[Codex] removed {removed} bridge-owned reasoning item(s) for native upstream");
    }
    removed
}

/// Remove thinking/redacted_thinking blocks that carry a bridge envelope
/// (an OpenAI reasoning item) before replaying history to native Anthropic,
/// which would reject the foreign signature. When the last assistant tool_use
/// turn is left without a leading thinking block while thinking is enabled,
/// top-level `thinking` is removed too (the same rule the signature rectifier
/// applies after a failure), so no failed call + retry is needed.
pub(crate) fn strip_bridge_thinking_blocks(body: &mut Value) -> usize {
    let mut removed = 0usize;
    if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
        for message in messages.iter_mut() {
            if message.get("role").and_then(Value::as_str) != Some("assistant") {
                continue;
            }
            let Some(content) = message.get_mut("content").and_then(Value::as_array_mut) else {
                continue;
            };
            let is_bridge_block = |block: &Value| match block.get("type").and_then(Value::as_str) {
                Some("thinking") => block
                    .get("signature")
                    .and_then(Value::as_str)
                    .is_some_and(is_bridge_envelope),
                Some("redacted_thinking") => block
                    .get("data")
                    .and_then(Value::as_str)
                    .is_some_and(is_bridge_envelope),
                _ => false,
            };
            let count = content
                .iter()
                .filter(|block| is_bridge_block(block))
                .count();
            if count == 0 {
                continue;
            }
            removed += count;
            let fallback_text = content
                .iter()
                .filter(|block| is_bridge_block(block))
                .filter_map(|block| block.get("thinking").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n");
            content.retain(|block| !is_bridge_block(block));
            if content.is_empty() {
                // Anthropic rejects an empty assistant turn: keep the visible text.
                let text = if fallback_text.is_empty() {
                    "(reasoning omitted)".to_string()
                } else {
                    fallback_text
                };
                content.push(json!({ "type": "text", "text": text }));
            }
        }
    }
    if removed > 0 {
        let messages = body
            .get("messages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if crate::proxy::thinking_rectifier::should_remove_top_level_thinking(body, &messages) {
            if let Some(obj) = body.as_object_mut() {
                obj.remove("thinking");
            }
        }
        log::debug!(
            "[Claude] removed {removed} bridge-owned thinking block(s) for native Anthropic"
        );
    }
    removed
}

pub(crate) fn reasoning_summary_text(item: &Value) -> String {
    item.get("summary")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| {
            matches!(
                part.get("type").and_then(Value::as_str),
                Some("summary_text" | "reasoning_text")
            )
            .then(|| part.get("text").and_then(Value::as_str))
            .flatten()
        })
        .collect::<Vec<_>>()
        .join("")
}

pub(crate) fn encode_openai_reasoning_item(item: &Value) -> Option<String> {
    if item.get("type").and_then(Value::as_str) != Some("reasoning") {
        return None;
    }
    let bytes = serde_json::to_vec(item).ok()?;
    Some(format!(
        "{OPENAI_REASONING_ITEM_PREFIX}{}",
        URL_SAFE_NO_PAD.encode(bytes)
    ))
}

pub(crate) fn decode_openai_reasoning_item(encoded: &str) -> Option<Value> {
    let payload = encoded.strip_prefix(OPENAI_REASONING_ITEM_PREFIX)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let item: Value = serde_json::from_slice(&bytes).ok()?;
    (item.get("type").and_then(Value::as_str) == Some("reasoning")).then_some(item)
}

pub(crate) fn anthropic_block_from_openai_reasoning_item(item: &Value) -> Option<Value> {
    if item.get("type").and_then(Value::as_str) != Some("reasoning") {
        return None;
    }

    let text = reasoning_summary_text(item);
    let has_encrypted_content = item
        .get("encrypted_content")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty());

    if has_encrypted_content {
        let envelope = encode_openai_reasoning_item(item)?;
        if text.is_empty() {
            return Some(json!({
                "type": "redacted_thinking",
                "data": envelope
            }));
        }
        return Some(json!({
            "type": "thinking",
            "thinking": text,
            "signature": envelope
        }));
    }

    (!text.is_empty()).then(|| {
        json!({
            "type": "thinking",
            "thinking": text
        })
    })
}

pub(crate) fn openai_reasoning_item_from_anthropic_block(block: &Value) -> Option<Value> {
    match block.get("type").and_then(Value::as_str) {
        Some("thinking") => block
            .get("signature")
            .and_then(Value::as_str)
            .and_then(decode_openai_reasoning_item),
        Some("redacted_thinking") => block
            .get("data")
            .and_then(Value::as_str)
            .and_then(decode_openai_reasoning_item),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_only_anthropic_bridge_reasoning_items_in_order() {
        let mut body = json!({
            "input": [
                {"type": "message", "role": "user", "content": "a"},
                {"type": "reasoning", "id": "rs_b", "encrypted_content": "ccswitch-anthropic-thinking-v1:abc"},
                {"type": "function_call", "call_id": "c1", "name": "f", "arguments": "{}"},
                {"type": "reasoning", "id": "rs_real", "encrypted_content": "gAAAA-native"},
                {"type": "function_call_output", "call_id": "c1", "output": "ok"}
            ]
        });
        assert_eq!(strip_bridge_reasoning_items(&mut body), 1);
        let kinds: Vec<&str> = body["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            vec![
                "message",
                "function_call",
                "reasoning",
                "function_call_output"
            ]
        );
        assert_eq!(body["input"][2]["id"], "rs_real");
    }

    /// CCS-219: summary-only items built from unsigned thinking have no
    /// envelope; their bridge id marks them.
    #[test]
    fn strips_summary_only_bridge_reasoning_items() {
        let mut body = json!({
            "input": [
                {"type": "reasoning", "id": bridge_reasoning_item_id("resp_msg_1", 0),
                 "summary": [{"type": "summary_text", "text": "plan"}]},
                {"type": "message", "role": "assistant", "content": "done"},
                {"type": "reasoning", "id": "rs_native", "summary": []}
            ]
        });
        assert_eq!(strip_bridge_reasoning_items(&mut body), 1);
        assert_eq!(body["input"][0]["type"], "message");
        assert_eq!(body["input"][1]["id"], "rs_native");
    }

    #[test]
    fn native_reasoning_items_are_byte_identical() {
        let mut body = json!({
            "input": [
                {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "gAAAA"}
            ]
        });
        let before = serde_json::to_string(&body).unwrap();
        assert_eq!(strip_bridge_reasoning_items(&mut body), 0);
        assert_eq!(serde_json::to_string(&body).unwrap(), before);
    }

    #[test]
    fn strips_bridge_thinking_and_disables_thinking_for_tool_turn() {
        let envelope = encode_openai_reasoning_item(&json!({
            "type": "reasoning", "id": "rs_1", "encrypted_content": "opaque"
        }))
        .unwrap();
        let mut body = json!({
            "thinking": {"type": "enabled", "budget_tokens": 1024},
            "messages": [
                {"role": "user", "content": "go"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "plan", "signature": envelope},
                    {"type": "tool_use", "id": "t1", "name": "f", "input": {}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}
                ]}
            ]
        });
        assert_eq!(strip_bridge_thinking_blocks(&mut body), 1);
        assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
        assert!(body.get("thinking").is_none());
    }

    #[test]
    fn genuine_anthropic_thinking_is_kept() {
        let mut body = json!({
            "thinking": {"type": "enabled", "budget_tokens": 1024},
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "plan", "signature": "EqQBCkYIBxgCKkA"},
                    {"type": "redacted_thinking", "data": "EmwKAhgB"},
                    {"type": "text", "text": "hi"}
                ]}
            ]
        });
        let before = body.clone();
        assert_eq!(strip_bridge_thinking_blocks(&mut body), 0);
        assert_eq!(body, before);
    }

    #[test]
    fn openai_reasoning_item_round_trips_through_thinking_signature() {
        let item = json!({
            "id": "rs_1",
            "type": "reasoning",
            "summary": [{"type": "summary_text", "text": "Need a tool."}],
            "encrypted_content": "opaque"
        });
        let block = anthropic_block_from_openai_reasoning_item(&item).unwrap();
        assert_eq!(block["type"], "thinking");
        assert_eq!(
            openai_reasoning_item_from_anthropic_block(&block),
            Some(item)
        );
    }

    #[test]
    fn encrypted_item_without_summary_uses_redacted_thinking() {
        let item = json!({
            "id": "rs_2",
            "type": "reasoning",
            "summary": [],
            "encrypted_content": "opaque"
        });
        let block = anthropic_block_from_openai_reasoning_item(&item).unwrap();
        assert_eq!(block["type"], "redacted_thinking");
        assert_eq!(
            openai_reasoning_item_from_anthropic_block(&block),
            Some(item)
        );
    }
}

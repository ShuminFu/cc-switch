//! Opaque reasoning transport helpers shared by the Messages ↔ Responses bridge.
//!
//! The Anthropic Messages protocol has no field for an OpenAI Responses
//! `reasoning` item. To keep stateless tool loops lossless, the complete item is
//! carried in a versioned thinking signature/redacted-thinking payload and
//! restored when the client replays the assistant message.

use crate::proxy::codec::model::{Block, BlockKind};
use crate::proxy::codec::{open_envelope, seal_envelope};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

pub(crate) const OPENAI_REASONING_ITEM_PREFIX: &str = "ccswitch-openai-reasoning-v1:";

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
    seal_envelope(OPENAI_REASONING_ITEM_PREFIX, item)
}

pub(crate) fn decode_openai_reasoning_item(encoded: &str) -> Option<Value> {
    let item = open_envelope(OPENAI_REASONING_ITEM_PREFIX, encoded)?;
    (item.get("type").and_then(Value::as_str) == Some("reasoning")).then_some(item)
}

/// A Responses reasoning item as a thinking block (signed with the sealed item
/// when it carries encrypted content; redacted when it has no summary text).
pub(crate) fn block_from_openai_reasoning_item(item: &Value) -> Option<Block> {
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
            return Some(Block::redacted_thinking(envelope));
        }
        return Some(Block::thinking(text, Some(envelope)));
    }

    (!text.is_empty()).then(|| Block::thinking(text, None))
}

#[cfg(test)]
pub(crate) fn anthropic_block_from_openai_reasoning_item(item: &Value) -> Option<Value> {
    block_from_openai_reasoning_item(item).map(|block| block.to_anthropic())
}

/// The Responses reasoning item a bridge-owned thinking block carries, if any.
pub(crate) fn openai_reasoning_item_from_block(block: &Block) -> Option<Value> {
    match &block.kind {
        BlockKind::Thinking {
            signature: Some(signature),
            ..
        } => decode_openai_reasoning_item(signature),
        BlockKind::RedactedThinking { data: Some(data) } => decode_openai_reasoning_item(data),
        _ => None,
    }
}

#[cfg(test)]
fn openai_reasoning_item_from_anthropic_block(block: &Value) -> Option<Value> {
    openai_reasoning_item_from_block(&Block::from_anthropic(block.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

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

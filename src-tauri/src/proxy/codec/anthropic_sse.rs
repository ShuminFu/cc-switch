//! Anthropic Messages SSE encoder shared by every `* → Anthropic` stream
//! bridge (Chat, Responses, Gemini).
//!
//! The bridges used to hand-build each event with `json!` + `format!`; the
//! envelopes live here once so a wire fix cannot drift between converters.

use bytes::Bytes;
use serde_json::{json, Value};

/// One SSE frame: `event: {name}\ndata: {json}\n\n`.
pub(crate) fn frame(name: &str, payload: &Value) -> Bytes {
    Bytes::from(format!(
        "event: {name}\ndata: {}\n\n",
        serde_json::to_string(payload).unwrap_or_default()
    ))
}

/// Anthropic usage with no tokens reported.
pub(crate) fn zero_usage() -> Value {
    json!({ "input_tokens": 0, "output_tokens": 0 })
}

pub(crate) fn message_start(id: &str, model: &str, usage: Value) -> Bytes {
    frame(
        "message_start",
        &json!({
            "type": "message_start",
            "message": {
                "id": id,
                "type": "message",
                "role": "assistant",
                "model": model,
                "usage": usage
            }
        }),
    )
}

pub(crate) fn block_start(index: u32, content_block: Value) -> Bytes {
    frame(
        "content_block_start",
        &json!({ "type": "content_block_start", "index": index, "content_block": content_block }),
    )
}

pub(crate) fn tool_use_start(index: u32, id: &str, name: &str) -> Bytes {
    block_start(index, json!({ "type": "tool_use", "id": id, "name": name }))
}

/// Start of a non-tool block by kind (`"text"` or `"thinking"`).
pub(crate) fn kind_start(index: u32, kind: &str) -> Bytes {
    block_start(index, json!({ "type": kind, kind: "" }))
}

fn block_delta(index: u32, delta: Value) -> Bytes {
    frame(
        "content_block_delta",
        &json!({ "type": "content_block_delta", "index": index, "delta": delta }),
    )
}

/// Delta for a non-tool block by kind (`"text"` or `"thinking"`).
pub(crate) fn kind_delta(index: u32, kind: &str, text: &str) -> Bytes {
    block_delta(
        index,
        json!({ "type": format!("{kind}_delta"), kind: text }),
    )
}

pub(crate) fn input_json_delta(index: u32, partial_json: &str) -> Bytes {
    block_delta(
        index,
        json!({ "type": "input_json_delta", "partial_json": partial_json }),
    )
}

pub(crate) fn block_stop(index: u32) -> Bytes {
    frame(
        "content_block_stop",
        &json!({ "type": "content_block_stop", "index": index }),
    )
}

pub(crate) fn message_delta(stop_reason: Value, usage: Value) -> Bytes {
    frame(
        "message_delta",
        &json!({
            "type": "message_delta",
            "delta": { "stop_reason": stop_reason, "stop_sequence": null },
            "usage": usage
        }),
    )
}

pub(crate) fn message_stop() -> Bytes {
    frame("message_stop", &json!({ "type": "message_stop" }))
}

pub(crate) fn error(error_type: &str, message: &str) -> Bytes {
    frame(
        "error",
        &json!({ "type": "error", "error": { "type": error_type, "message": message } }),
    )
}

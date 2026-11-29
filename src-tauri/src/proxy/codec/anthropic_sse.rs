//! Anthropic Messages SSE encoder shared by every `* → Anthropic` stream
//! bridge (Chat, Responses, Gemini).
//!
//! The bridges used to hand-build each event with `json!` + `format!`; the
//! envelopes live here once so a wire fix cannot drift between converters.

use crate::proxy::error::ProxyError;
use crate::proxy::sse::{take_sse_block, SseEvent};
use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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

pub(crate) fn signature_delta(index: u32, signature: &str) -> Bytes {
    block_delta(
        index,
        json!({ "type": "signature_delta", "signature": signature }),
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

/// Replays a complete Anthropic message as the full SSE lifecycle (used when
/// an upstream ignored `stream:true` and returned one JSON document).
pub(crate) fn message_to_events(message: &Value) -> Vec<Bytes> {
    let usage = message.get("usage").cloned().unwrap_or_else(|| json!({}));
    let mut start_usage = usage.clone();
    start_usage["output_tokens"] = json!(0);
    let str_of = |v: &Value, key: &str| v.get(key).cloned().unwrap_or_else(|| json!(""));
    let mut events = vec![frame(
        "message_start",
        &json!({
            "type": "message_start",
            "message": {
                "id": str_of(message, "id"),
                "type": "message",
                "role": "assistant",
                "model": str_of(message, "model"),
                "usage": start_usage
            }
        }),
    )];
    let blocks = message.get("content").and_then(Value::as_array);
    for (index, block) in blocks.into_iter().flatten().enumerate() {
        let index = index as u32;
        let text_of = |key: &str| {
            block
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        };
        match block.get("type").and_then(Value::as_str) {
            Some(kind @ ("text" | "thinking")) => {
                events.push(kind_start(index, kind));
                if let Some(text) = text_of(kind) {
                    events.push(kind_delta(index, kind, text));
                }
                if kind == "thinking" {
                    if let Some(signature) = text_of("signature") {
                        events.push(signature_delta(index, signature));
                    }
                }
            }
            Some("tool_use") => {
                let start = json!({
                    "type": "tool_use",
                    "id": str_of(block, "id"),
                    "name": str_of(block, "name"),
                    "input": {}
                });
                events.push(block_start(index, start));
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                let input = serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_string());
                events.push(input_json_delta(index, &input));
            }
            Some("redacted_thinking") => events.push(block_start(index, block.clone())),
            _ => continue,
        }
        events.push(block_stop(index));
    }
    let stop_reason = message.get("stop_reason").cloned().unwrap_or(Value::Null);
    events.push(message_delta(stop_reason, usage));
    events.push(message_stop());
    events
}

/// Aggregates an Anthropic Messages SSE body into one non-streaming message
/// (the decode-side counterpart of [`message_to_events`]).
///
/// Used when an upstream returned SSE for a `stream:false` request without the
/// `text/event-stream` header (#2234). A last event missing its trailing blank
/// line (truncated stream) is still processed.
pub(crate) fn collect_message(body: &str) -> Result<Value, ProxyError> {
    let mut buffer = body.to_string();
    let mut frames = Vec::new();
    while let Some(frame) = take_sse_block(&mut buffer) {
        frames.push(frame);
    }
    if !buffer.trim().is_empty() {
        frames.push(buffer);
    }

    let mut message: Option<Value> = None;
    // Blocks by content index, plus the partial_json accumulator for tool_use.
    let mut blocks: BTreeMap<u64, Value> = BTreeMap::new();
    let mut json_accum: BTreeMap<u64, String> = BTreeMap::new();
    let mut stop_reason: Option<String> = None;
    let mut delta_output_tokens: Option<u64> = None;
    let mut saw_message_stop = false;
    for frame in frames {
        let data = SseEvent::parse(&frame)
            .map(|event| event.data)
            .unwrap_or_default();
        if data.trim().is_empty() || data.trim() == "[DONE]" {
            continue;
        }
        // Skip events that cannot be parsed (ping, etc.)
        let Ok(value) = serde_json::from_str::<Value>(data.trim()) else {
            continue;
        };
        let index = value.get("index").and_then(Value::as_u64);
        match (
            value.get("type").and_then(Value::as_str).unwrap_or(""),
            index,
        ) {
            ("message_start", _) => {
                if let Some(msg) = value.get("message") {
                    message = Some(msg.clone());
                }
            }
            ("content_block_start", Some(index)) => {
                let block = value.get("content_block").cloned().unwrap_or(json!({}));
                blocks.insert(index, block);
                json_accum.entry(index).or_default();
            }
            ("content_block_delta", Some(index)) => {
                let delta = value.get("delta").cloned().unwrap_or(json!({}));
                let text_of = |key: &str| delta.get(key).and_then(Value::as_str);
                match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                    kind @ ("text_delta" | "thinking_delta") => {
                        let field = kind.trim_end_matches("_delta");
                        if let Some(text) = text_of(field) {
                            let block = blocks.entry(index).or_insert(json!({}));
                            let existing = block.get(field).and_then(Value::as_str).unwrap_or("");
                            block[field] = json!(format!("{existing}{text}"));
                        }
                    }
                    "signature_delta" => {
                        if let Some(signature) = text_of("signature") {
                            blocks.entry(index).or_insert(json!({}))["signature"] =
                                json!(signature);
                        }
                    }
                    "input_json_delta" => {
                        if let Some(partial) = text_of("partial_json") {
                            json_accum.entry(index).or_default().push_str(partial);
                        }
                    }
                    _ => {}
                }
            }
            ("content_block_stop", Some(index)) => {
                let accum = json_accum.get(&index).filter(|a| !a.trim().is_empty());
                if let (Some(accum), Some(block)) = (accum, blocks.get_mut(&index)) {
                    block["input"] = serde_json::from_str(accum).unwrap_or_else(|_| json!({}));
                }
            }
            ("message_delta", _) => {
                if let Some(reason) = value.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    stop_reason = Some(reason.to_string());
                }
                if let Some(output) = value
                    .pointer("/usage/output_tokens")
                    .and_then(Value::as_u64)
                {
                    delta_output_tokens = Some(output);
                }
            }
            ("message_stop", _) => saw_message_stop = true,
            ("error", _) => {
                let msg = value
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("upstream anthropic SSE error");
                return Err(ProxyError::TransformError(format!(
                    "anthropic SSE error event: {msg}"
                )));
            }
            _ => {}
        }
    }

    let mut message = message.ok_or_else(|| {
        ProxyError::TransformError("anthropic SSE aggregation: missing message_start event".into())
    })?;
    if !saw_message_stop && stop_reason.is_none() {
        if blocks.is_empty() {
            return Err(ProxyError::TransformError(
                "anthropic SSE aggregation: stream ended before message_stop".to_string(),
            ));
        }
        // Preserve partial content but make the truncation visible to Codex instead
        // of returning a normal completed response.
        stop_reason = Some("max_tokens".to_string());
    }
    message["content"] = json!(blocks.into_values().collect::<Vec<_>>());
    if let Some(reason) = stop_reason {
        message["stop_reason"] = json!(reason);
    }
    if let Some(output) = delta_output_tokens {
        // message_delta's usage.output_tokens is cumulative, overriding message_start's 0.
        if let Some(usage) = message.get_mut("usage").and_then(Value::as_object_mut) {
            usage.insert("output_tokens".to_string(), json!(output));
        }
    }
    Ok(message)
}

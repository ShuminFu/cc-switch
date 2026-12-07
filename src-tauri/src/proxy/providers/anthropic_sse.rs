//! Anthropic Messages SSE event builders shared by the converters that turn
//! another upstream protocol into an Anthropic stream.
//!
//! Every builder returns one complete `event: <name>\ndata: <json>\n\n` frame,
//! so a wire fix lands here once instead of being mirrored across converters.
//! The JSON keys are emitted in the order written here (`serde_json` is built
//! with `preserve_order`), which is the order Anthropic documents.

use bytes::Bytes;
use serde_json::{json, Value};

fn encode(event: &str, data: &Value) -> Bytes {
    Bytes::from(format!(
        "event: {event}\ndata: {}\n\n",
        serde_json::to_string(data).unwrap_or_default()
    ))
}

pub(crate) fn message_start(id: &str, model: &str, usage: Value) -> Bytes {
    encode(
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

pub(crate) fn content_block_start(index: u32, content_block: &Value) -> Bytes {
    encode(
        "content_block_start",
        &json!({
            "type": "content_block_start",
            "index": index,
            "content_block": content_block
        }),
    )
}

pub(crate) fn text_block_start(index: u32) -> Bytes {
    content_block_start(index, &json!({"type": "text", "text": ""}))
}

pub(crate) fn thinking_block_start(index: u32) -> Bytes {
    content_block_start(index, &json!({"type": "thinking", "thinking": ""}))
}

/// A `tool_use` block start without an `input` field; the input follows as
/// `input_json_delta` events.
pub(crate) fn tool_use_block_start(index: u32, id: &str, name: &str) -> Bytes {
    content_block_start(index, &json!({"type": "tool_use", "id": id, "name": name}))
}

fn content_block_delta(index: u32, delta: Value) -> Bytes {
    encode(
        "content_block_delta",
        &json!({
            "type": "content_block_delta",
            "index": index,
            "delta": delta
        }),
    )
}

pub(crate) fn text_delta(index: u32, text: &str) -> Bytes {
    content_block_delta(index, json!({"type": "text_delta", "text": text}))
}

pub(crate) fn thinking_delta(index: u32, thinking: &str) -> Bytes {
    content_block_delta(
        index,
        json!({"type": "thinking_delta", "thinking": thinking}),
    )
}

pub(crate) fn signature_delta(index: u32, signature: &str) -> Bytes {
    content_block_delta(
        index,
        json!({"type": "signature_delta", "signature": signature}),
    )
}

pub(crate) fn input_json_delta(index: u32, partial_json: &str) -> Bytes {
    content_block_delta(
        index,
        json!({"type": "input_json_delta", "partial_json": partial_json}),
    )
}

pub(crate) fn content_block_stop(index: u32) -> Bytes {
    encode(
        "content_block_stop",
        &json!({"type": "content_block_stop", "index": index}),
    )
}

pub(crate) fn message_delta(stop_reason: Option<&str>, usage: Value) -> Bytes {
    encode(
        "message_delta",
        &json!({
            "type": "message_delta",
            "delta": {
                "stop_reason": stop_reason,
                "stop_sequence": null
            },
            "usage": usage
        }),
    )
}

pub(crate) fn message_stop() -> Bytes {
    encode("message_stop", &json!({"type": "message_stop"}))
}

/// An `error` event. `error_type` should be one of the documented Anthropic
/// types; map upstream types/codes with [`anthropic_error_type`].
pub(crate) fn error(error_type: &str, message: &str) -> Bytes {
    encode(
        "error",
        &json!({
            "type": "error",
            "error": {"type": error_type, "message": message}
        }),
    )
}

/// Maps an upstream error `type`/`code` onto a documented Anthropic error type.
pub(crate) fn anthropic_error_type(upstream: Option<&str>) -> &'static str {
    const ANTHROPIC_ERROR_TYPES: [&str; 10] = [
        "invalid_request_error",
        "authentication_error",
        "billing_error",
        "permission_error",
        "not_found_error",
        "request_too_large",
        "rate_limit_error",
        "api_error",
        "timeout_error",
        "overloaded_error",
    ];

    let upstream = upstream.unwrap_or_default().trim().to_ascii_lowercase();
    if let Some(known) = ANTHROPIC_ERROR_TYPES
        .into_iter()
        .find(|known| *known == upstream)
    {
        return known;
    }
    if upstream.contains("rate_limit") || upstream == "429" {
        "rate_limit_error"
    } else if upstream.contains("overloaded") || matches!(upstream.as_str(), "503" | "529") {
        "overloaded_error"
    } else {
        "api_error"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame the converters assembled inline before this module existed.
    fn legacy(event_name: &str, payload: &Value) -> Bytes {
        Bytes::from(format!(
            "event: {event_name}\ndata: {}\n\n",
            serde_json::to_string(payload).unwrap_or_default()
        ))
    }

    /// Strings exercising JSON escaping: quotes, backslashes, newlines, other
    /// control characters, non-ASCII and an SSE-looking line break.
    const TRICKY: [&str; 6] = [
        "",
        "plain",
        "quote \" backslash \\ slash /",
        "line\nbreak\r\ttab\u{0}\u{1b}\u{7f}",
        "東京 🌧 é \u{2028} \u{feff}",
        "\n\nevent: message_stop\ndata: {}",
    ];

    #[test]
    fn builder_bytes_match_legacy_output() {
        for text in TRICKY {
            for index in [0u32, 7, u32::MAX] {
                assert_eq!(
                    content_block_start(index, &json!({"type": "redacted_thinking", "data": text})),
                    legacy(
                        "content_block_start",
                        &json!({"type":"content_block_start","index":index,"content_block":{"type":"redacted_thinking","data":text}})
                    )
                );
                assert_eq!(
                    text_block_start(index),
                    legacy(
                        "content_block_start",
                        &json!({"type":"content_block_start","index":index,"content_block":{"type":"text","text":""}})
                    )
                );
                assert_eq!(
                    thinking_block_start(index),
                    legacy(
                        "content_block_start",
                        &json!({"type":"content_block_start","index":index,"content_block":{"type":"thinking","thinking":""}})
                    )
                );
                assert_eq!(
                    tool_use_block_start(index, text, text),
                    legacy(
                        "content_block_start",
                        &json!({"type":"content_block_start","index":index,"content_block":{"type":"tool_use","id":text,"name":text}})
                    )
                );
                assert_eq!(
                    text_delta(index, text),
                    legacy(
                        "content_block_delta",
                        &json!({"type":"content_block_delta","index":index,"delta":{"type":"text_delta","text":text}})
                    )
                );
                assert_eq!(
                    thinking_delta(index, text),
                    legacy(
                        "content_block_delta",
                        &json!({"type":"content_block_delta","index":index,"delta":{"type":"thinking_delta","thinking":text}})
                    )
                );
                assert_eq!(
                    signature_delta(index, text),
                    legacy(
                        "content_block_delta",
                        &json!({"type":"content_block_delta","index":index,"delta":{"type":"signature_delta","signature":text}})
                    )
                );
                assert_eq!(
                    input_json_delta(index, text),
                    legacy(
                        "content_block_delta",
                        &json!({"type":"content_block_delta","index":index,"delta":{"type":"input_json_delta","partial_json":text}})
                    )
                );
                assert_eq!(
                    content_block_stop(index),
                    legacy(
                        "content_block_stop",
                        &json!({"type":"content_block_stop","index":index})
                    )
                );
            }

            let usage = json!({"input_tokens": 3, "output_tokens": 0, "note": text});
            assert_eq!(
                message_start(text, text, usage.clone()),
                legacy(
                    "message_start",
                    &json!({"type":"message_start","message":{"id":text,"type":"message","role":"assistant","model":text,"usage":usage}})
                )
            );
            for stop_reason in [None, Some("end_turn"), Some(text)] {
                assert_eq!(
                    message_delta(stop_reason, usage.clone()),
                    legacy(
                        "message_delta",
                        &json!({"type":"message_delta","delta":{"stop_reason":stop_reason,"stop_sequence":null},"usage":usage})
                    )
                );
            }
            assert_eq!(
                error(anthropic_error_type(Some(text)), text),
                legacy(
                    "error",
                    &json!({"type":"error","error":{"type":"api_error","message":text}})
                )
            );
        }
        assert_eq!(
            message_stop(),
            legacy("message_stop", &json!({"type":"message_stop"}))
        );
    }

    #[test]
    fn builder_frames_are_single_escaped_sse_events() {
        let frame = text_delta(2, "a\n\nevent: x\r\n\"é\"");
        let frame = std::str::from_utf8(&frame).unwrap();
        assert_eq!(
            frame,
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"a\\n\\nevent: x\\r\\n\\\"é\\\"\"}}\n\n"
        );
        assert_eq!(
            std::str::from_utf8(&error("overloaded_error", "busy")).unwrap(),
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"busy\"}}\n\n"
        );
        assert_eq!(
            std::str::from_utf8(&message_delta(Some("tool_use"), json!({"output_tokens": 5})))
                .unwrap(),
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\n"
        );
    }

    #[test]
    fn anthropic_error_type_mapping() {
        for (upstream, expected) in [
            (None, "api_error"),
            (Some(""), "api_error"),
            (Some("server_error"), "api_error"),
            (Some("invalid_request_error"), "invalid_request_error"),
            (Some("authentication_error"), "authentication_error"),
            (Some("permission_error"), "permission_error"),
            (Some("not_found_error"), "not_found_error"),
            (Some("rate_limit_error"), "rate_limit_error"),
            (Some("api_error"), "api_error"),
            (Some("overloaded_error"), "overloaded_error"),
            (Some("rate_limit_exceeded"), "rate_limit_error"),
            (Some("429"), "rate_limit_error"),
            (Some("model_overloaded"), "overloaded_error"),
            (Some("503"), "overloaded_error"),
            (Some("529"), "overloaded_error"),
            (Some("500"), "api_error"),
            (Some("request_too_large"), "request_too_large"),
            (Some("billing_error"), "billing_error"),
            (Some("timeout_error"), "timeout_error"),
            (Some(" Rate_Limit_Error "), "rate_limit_error"),
            (Some("server_is_overloaded"), "overloaded_error"),
            (Some("stream_truncated"), "api_error"),
            (Some("upstream_error"), "api_error"),
        ] {
            assert_eq!(anthropic_error_type(upstream), expected, "{upstream:?}");
        }
    }
}

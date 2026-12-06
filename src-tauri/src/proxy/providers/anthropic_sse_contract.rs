//! Test-only Anthropic SSE protocol-contract checker.
//!
//! The converters that emit Anthropic SSE (`streaming.rs`,
//! `streaming_responses.rs`, `streaming_gemini.rs`) are tested through shared
//! helpers that run every converted stream through
//! [`assert_anthropic_sse_contract`]. The checker verifies the global stream
//! shape that Anthropic SDKs rely on, independent of the scenario under test.
//!
//! The mode is inferred from the stream: if any `error` event is present the
//! **Errored** rules apply, otherwise the **Complete** rules.
//!
//! Complete rules:
//! 1. Exactly one `message_start`, as the first non-`ping` event.
//! 2. `content_block_start.index` is 0, 1, 2… in emission order.
//! 3. Deltas and stops reference a currently open block, and the delta type
//!    matches the block type (`text_delta`/`citations_delta` ↔ text,
//!    `thinking_delta`/`signature_delta` ↔ thinking, `input_json_delta` ↔
//!    tool_use, no deltas for `redacted_thinking`); no double start or stop.
//! 4. All blocks are closed before `message_delta`.
//! 5. Exactly one `message_delta`, then `message_stop` as the last event.
//! 6. The concatenated `input_json_delta` of each tool_use block is empty or
//!    parses to a JSON object.
//! 7. The SSE `event:` name equals `data.type` when both are present.
//!
//! Errored rules:
//! - Exactly one `error` event, and it is the last event.
//! - Zero or one `message_start`; if present, it is the first non-`ping` event.
//! - No `message_stop`.
//! - Rules 2, 3, 6 (closed blocks only) and 7 hold for the events before the
//!   error. Unclosed blocks are allowed.
//!
//! Every event must also be well formed (rule 0): its `data:` is a JSON object
//! with a known string `type`.
//!
//! Violations name the rule and the event index (0-based, counting every
//! parsed event including `ping`).

use crate::proxy::sse::strip_sse_field;
use serde_json::Value;
use std::collections::HashMap;

const KNOWN_EVENT_TYPES: &[&str] = &[
    "message_start",
    "content_block_start",
    "content_block_delta",
    "content_block_stop",
    "message_delta",
    "message_stop",
    "ping",
    "error",
];

/// Parse raw Anthropic SSE text into `(event name, data JSON)` pairs.
///
/// Blocks without a `data:` line are skipped. A `data:` payload that is not
/// valid JSON is returned as a `Value::String` so the checker can report it as
/// a rule-0 violation with its event index.
pub(crate) fn parse_anthropic_sse(raw: &str) -> Vec<(Option<String>, Value)> {
    let normalized = raw.replace("\r\n", "\n");
    normalized
        .split("\n\n")
        .filter_map(|block| {
            let mut event_name: Option<String> = None;
            let mut data_lines: Vec<&str> = Vec::new();
            for line in block.lines() {
                if let Some(name) = strip_sse_field(line, "event") {
                    event_name = Some(name.trim().to_string());
                } else if let Some(data) = strip_sse_field(line, "data") {
                    data_lines.push(data);
                }
            }
            if data_lines.is_empty() {
                return None;
            }
            let data = data_lines.join("\n");
            let value = serde_json::from_str::<Value>(&data).unwrap_or(Value::String(data));
            Some((event_name, value))
        })
        .collect()
}

/// Assert that `raw` satisfies the Anthropic SSE contract (see module docs).
///
/// Panics with the violated rule, the event index and the full parsed event
/// list on failure.
pub(crate) fn assert_anthropic_sse_contract(raw: &str) {
    if let Err(violation) = check_anthropic_sse_contract(raw) {
        let dump = parse_anthropic_sse(raw)
            .iter()
            .enumerate()
            .map(|(i, (name, data))| format!("  #{i} [{}] {data}", name.as_deref().unwrap_or("-")))
            .collect::<Vec<_>>()
            .join("\n");
        panic!("Anthropic SSE contract violated: {violation}\nevents:\n{dump}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Complete,
    Errored,
}

#[derive(Debug)]
struct OpenBlock {
    block_type: String,
    tool_json: String,
}

fn violation(rule: &str, index: usize, event_type: &str, detail: impl AsRef<str>) -> String {
    format!(
        "rule {rule} at event #{index} ({event_type}): {}",
        detail.as_ref()
    )
}

fn allowed_delta_types(block_type: &str) -> &'static [&'static str] {
    match block_type {
        "text" => &["text_delta", "citations_delta"],
        "thinking" => &["thinking_delta", "signature_delta"],
        "tool_use" | "server_tool_use" => &["input_json_delta"],
        // redacted_thinking and result blocks carry their full payload in
        // content_block_start and never receive deltas.
        _ => &[],
    }
}

fn is_tool_block(block_type: &str) -> bool {
    matches!(block_type, "tool_use" | "server_tool_use")
}

fn check_tool_json(
    block: &OpenBlock,
    index: usize,
    event_type: &str,
    block_index: u64,
) -> Result<(), String> {
    if !is_tool_block(&block.block_type) || block.tool_json.is_empty() {
        return Ok(());
    }
    match serde_json::from_str::<Value>(&block.tool_json) {
        Ok(Value::Object(_)) => Ok(()),
        Ok(other) => Err(violation(
            "6 (tool input JSON is empty or an object)",
            index,
            event_type,
            format!("block {block_index} input parses to a non-object: {other}"),
        )),
        Err(error) => Err(violation(
            "6 (tool input JSON is empty or an object)",
            index,
            event_type,
            format!(
                "block {block_index} input {:?} is not valid JSON: {error}",
                block.tool_json
            ),
        )),
    }
}

/// Check `raw` against the Anthropic SSE contract and describe the first
/// violation found.
pub(crate) fn check_anthropic_sse_contract(raw: &str) -> Result<(), String> {
    let events = parse_anthropic_sse(raw);

    // Rule 0 + rule 7: every event is a JSON object with a known type that
    // matches its SSE event name.
    let mut types: Vec<&str> = Vec::with_capacity(events.len());
    for (index, (name, data)) in events.iter().enumerate() {
        let Some(event_type) = data.get("type").and_then(Value::as_str) else {
            return Err(violation(
                "0 (well-formed event)",
                index,
                name.as_deref().unwrap_or("?"),
                format!("data is not a JSON object with a string `type`: {data}"),
            ));
        };
        if !KNOWN_EVENT_TYPES.contains(&event_type) {
            return Err(violation(
                "0 (well-formed event)",
                index,
                event_type,
                "unknown event type",
            ));
        }
        if let Some(name) = name.as_deref() {
            if name != event_type {
                return Err(violation(
                    "7 (event name equals data.type)",
                    index,
                    event_type,
                    format!("SSE event name is `{name}`"),
                ));
            }
        }
        types.push(event_type);
    }

    let error_count = types.iter().filter(|t| **t == "error").count();
    let mode = if error_count > 0 {
        Mode::Errored
    } else {
        Mode::Complete
    };

    let first_non_ping = types.iter().position(|t| *t != "ping");
    let message_start_count = types.iter().filter(|t| **t == "message_start").count();

    match mode {
        Mode::Complete => {
            // Rule 1.
            if message_start_count != 1 {
                let at = types
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| **t == "message_start")
                    .nth(1)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                return Err(violation(
                    "1 (exactly one message_start, first)",
                    at,
                    types.get(at).copied().unwrap_or("<none>"),
                    format!("found {message_start_count} message_start events"),
                ));
            }
            if let Some(first) = first_non_ping {
                if types[first] != "message_start" {
                    return Err(violation(
                        "1 (exactly one message_start, first)",
                        first,
                        types[first],
                        "first non-ping event is not message_start",
                    ));
                }
            }
        }
        Mode::Errored => {
            if error_count != 1 {
                let at = types
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| **t == "error")
                    .nth(1)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                return Err(violation(
                    "E1 (exactly one error event, last)",
                    at,
                    "error",
                    format!("found {error_count} error events"),
                ));
            }
            let error_at = types.iter().position(|t| *t == "error").unwrap_or(0);
            if error_at + 1 != types.len() {
                return Err(violation(
                    "E1 (exactly one error event, last)",
                    error_at + 1,
                    types[error_at + 1],
                    "event after the error event",
                ));
            }
            if message_start_count > 1 {
                let at = types
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| **t == "message_start")
                    .nth(1)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                return Err(violation(
                    "E2 (at most one message_start, first)",
                    at,
                    "message_start",
                    format!("found {message_start_count} message_start events"),
                ));
            }
            if message_start_count == 1 {
                let first = first_non_ping.unwrap_or(0);
                if types[first] != "message_start" {
                    return Err(violation(
                        "E2 (at most one message_start, first)",
                        first,
                        types[first],
                        "message_start is present but is not the first non-ping event",
                    ));
                }
            }
            if let Some(at) = types.iter().position(|t| *t == "message_stop") {
                return Err(violation(
                    "E3 (no message_stop in an errored stream)",
                    at,
                    "message_stop",
                    "errored stream must not report a successful message_stop",
                ));
            }
        }
    }

    // Rules 2, 3, 4, 5, 6 in one pass.
    let mut next_block_index: u64 = 0;
    let mut open_blocks: HashMap<u64, OpenBlock> = HashMap::new();
    let mut seen_message_delta: Option<usize> = None;
    let mut seen_message_stop: Option<usize> = None;

    for (index, (_, data)) in events.iter().enumerate() {
        let event_type = types[index];

        if let Some(stop_at) = seen_message_stop {
            return Err(violation(
                "5 (message_stop is the last event)",
                index,
                event_type,
                format!("event after message_stop at #{stop_at}"),
            ));
        }

        if let Some(delta_at) = seen_message_delta {
            if !matches!(event_type, "ping" | "message_stop" | "error") {
                return Err(violation(
                    "5 (message_delta is followed only by message_stop)",
                    index,
                    event_type,
                    format!("event after message_delta at #{delta_at}"),
                ));
            }
        }

        match event_type {
            "content_block_start" => {
                let Some(block_index) = data.get("index").and_then(Value::as_u64) else {
                    return Err(violation(
                        "2 (content_block_start indices are 0,1,2… in emission order)",
                        index,
                        event_type,
                        "missing numeric `index`",
                    ));
                };
                if open_blocks.contains_key(&block_index) {
                    return Err(violation(
                        "3 (no double start)",
                        index,
                        event_type,
                        format!("block {block_index} is already open"),
                    ));
                }
                if block_index != next_block_index {
                    return Err(violation(
                        "2 (content_block_start indices are 0,1,2… in emission order)",
                        index,
                        event_type,
                        format!("expected index {next_block_index}, got {block_index}"),
                    ));
                }
                next_block_index += 1;
                let block_type = data
                    .pointer("/content_block/type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if block_type.is_empty() {
                    return Err(violation(
                        "3 (block type is known)",
                        index,
                        event_type,
                        format!("block {block_index} has no content_block.type"),
                    ));
                }
                open_blocks.insert(
                    block_index,
                    OpenBlock {
                        block_type,
                        tool_json: String::new(),
                    },
                );
            }
            "content_block_delta" => {
                let block_index = data.get("index").and_then(Value::as_u64);
                let Some(block) = block_index.and_then(|i| open_blocks.get_mut(&i)) else {
                    return Err(violation(
                        "3 (delta references an open block)",
                        index,
                        event_type,
                        format!("block {block_index:?} is not open"),
                    ));
                };
                let delta_type = data
                    .pointer("/delta/type")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !allowed_delta_types(&block.block_type).contains(&delta_type) {
                    return Err(violation(
                        "3 (delta type matches block type)",
                        index,
                        event_type,
                        format!(
                            "`{delta_type}` delta on a `{}` block {}",
                            block.block_type,
                            block_index.unwrap_or_default()
                        ),
                    ));
                }
                if delta_type == "input_json_delta" {
                    match data.pointer("/delta/partial_json").and_then(Value::as_str) {
                        Some(partial) => block.tool_json.push_str(partial),
                        None => {
                            return Err(violation(
                                "3 (delta type matches block type)",
                                index,
                                event_type,
                                "input_json_delta without a string partial_json",
                            ));
                        }
                    }
                }
            }
            "content_block_stop" => {
                let block_index = data.get("index").and_then(Value::as_u64);
                let Some(block) = block_index.and_then(|i| open_blocks.remove(&i)) else {
                    return Err(violation(
                        "3 (stop references an open block, no double stop)",
                        index,
                        event_type,
                        format!("block {block_index:?} is not open"),
                    ));
                };
                check_tool_json(&block, index, event_type, block_index.unwrap_or_default())?;
            }
            "message_delta" => {
                if mode == Mode::Complete {
                    if !open_blocks.is_empty() {
                        let mut open: Vec<u64> = open_blocks.keys().copied().collect();
                        open.sort_unstable();
                        return Err(violation(
                            "4 (all blocks closed before message_delta)",
                            index,
                            event_type,
                            format!("blocks still open: {open:?}"),
                        ));
                    }
                    if seen_message_delta.is_some() {
                        return Err(violation(
                            "5 (exactly one message_delta)",
                            index,
                            event_type,
                            "duplicate message_delta",
                        ));
                    }
                }
                seen_message_delta = Some(index);
            }
            "message_stop" => {
                if seen_message_delta.is_none() {
                    return Err(violation(
                        "5 (message_delta precedes message_stop)",
                        index,
                        event_type,
                        "message_stop without a prior message_delta",
                    ));
                }
                seen_message_stop = Some(index);
            }
            _ => {}
        }
    }

    if mode == Mode::Complete {
        let last = events.len().saturating_sub(1);
        if seen_message_delta.is_none() {
            return Err(violation(
                "5 (exactly one message_delta, then message_stop last)",
                last,
                types.get(last).copied().unwrap_or("<none>"),
                "stream ended without message_delta",
            ));
        }
        if seen_message_stop.is_none() {
            return Err(violation(
                "5 (exactly one message_delta, then message_stop last)",
                last,
                types.get(last).copied().unwrap_or("<none>"),
                "stream ended without message_stop",
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sse(events: &[&str]) -> String {
        events
            .iter()
            .map(|data| {
                let value: Value = serde_json::from_str(data).expect("test event JSON");
                let name = value["type"].as_str().unwrap().to_string();
                format!("event: {name}\ndata: {data}\n\n")
            })
            .collect()
    }

    const START: &str = r#"{"type":"message_start","message":{"id":"m","type":"message","role":"assistant","model":"x","usage":{"input_tokens":0,"output_tokens":0}}}"#;
    const TEXT_START_0: &str =
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;
    const TEXT_DELTA_0: &str =
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}"#;
    const STOP_0: &str = r#"{"type":"content_block_stop","index":0}"#;
    const MESSAGE_DELTA: &str = r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":0,"output_tokens":0}}"#;
    const MESSAGE_STOP: &str = r#"{"type":"message_stop"}"#;
    const ERROR: &str = r#"{"type":"error","error":{"type":"api_error","message":"boom"}}"#;

    fn expect_violation(raw: &str, rule: &str, event_index: usize) {
        let err = check_anthropic_sse_contract(raw).expect_err("contract should be violated");
        assert!(
            err.starts_with(&format!("rule {rule}")),
            "expected rule {rule}, got: {err}"
        );
        assert!(
            err.contains(&format!("at event #{event_index} ")),
            "expected event #{event_index}, got: {err}"
        );
    }

    #[test]
    fn contract_accepts_minimal_complete_stream() {
        let raw = sse(&[START, MESSAGE_DELTA, MESSAGE_STOP]);
        assert_anthropic_sse_contract(&raw);

        let with_text = sse(&[
            START,
            TEXT_START_0,
            TEXT_DELTA_0,
            STOP_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        assert_anthropic_sse_contract(&with_text);

        // Leading pings and events without an `event:` line are accepted.
        let mut raw = String::from("event: ping\ndata: {\"type\":\"ping\"}\n\n");
        raw.push_str(&format!("data: {START}\n\n"));
        raw.push_str(&format!("data: {MESSAGE_DELTA}\n\n"));
        raw.push_str(&format!("data: {MESSAGE_STOP}\n\n"));
        assert_anthropic_sse_contract(&raw);
    }

    #[test]
    fn contract_rejects_duplicate_message_start() {
        let raw = sse(&[START, START, MESSAGE_DELTA, MESSAGE_STOP]);
        expect_violation(&raw, "1", 1);

        let errored = sse(&[START, START, ERROR]);
        expect_violation(&errored, "E2", 1);
    }

    #[test]
    fn contract_rejects_missing_or_late_message_start() {
        let raw = sse(&[TEXT_START_0, START, STOP_0, MESSAGE_DELTA, MESSAGE_STOP]);
        expect_violation(&raw, "1", 0);

        let none = sse(&[MESSAGE_DELTA, MESSAGE_STOP]);
        expect_violation(&none, "1", 0);
    }

    #[test]
    fn contract_rejects_out_of_order_index() {
        let start_1 =
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#;
        let raw = sse(&[START, start_1, MESSAGE_DELTA, MESSAGE_STOP]);
        expect_violation(&raw, "2", 1);
    }

    #[test]
    fn contract_rejects_double_start_and_double_stop() {
        let raw = sse(&[START, TEXT_START_0, TEXT_START_0]);
        expect_violation(&raw, "3", 2);

        let raw = sse(&[
            START,
            TEXT_START_0,
            STOP_0,
            STOP_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        expect_violation(&raw, "3", 3);
    }

    #[test]
    fn contract_rejects_unclosed_block_before_message_delta() {
        let raw = sse(&[
            START,
            TEXT_START_0,
            TEXT_DELTA_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        expect_violation(&raw, "4", 3);
    }

    #[test]
    fn contract_rejects_delta_type_mismatch() {
        let thinking_delta = r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"x"}}"#;
        let raw = sse(&[
            START,
            TEXT_START_0,
            thinking_delta,
            STOP_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        expect_violation(&raw, "3", 2);

        let redacted_start = r#"{"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking","data":"abc"}}"#;
        let raw = sse(&[
            START,
            redacted_start,
            thinking_delta,
            STOP_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        expect_violation(&raw, "3", 2);

        // A delta for a block that is not open.
        let raw = sse(&[START, TEXT_DELTA_0, MESSAGE_DELTA, MESSAGE_STOP]);
        expect_violation(&raw, "3", 1);
    }

    #[test]
    fn contract_rejects_invalid_tool_json() {
        let tool_start = r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Bash","input":{}}}"#;
        let bad_delta = r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"cmd\":"}}"#;
        let raw = sse(&[
            START,
            tool_start,
            bad_delta,
            STOP_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        expect_violation(&raw, "6", 3);

        let array_delta = r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"[1]"}}"#;
        let raw = sse(&[
            START,
            tool_start,
            array_delta,
            STOP_0,
            MESSAGE_DELTA,
            MESSAGE_STOP,
        ]);
        expect_violation(&raw, "6", 3);

        // Empty input is fine; an unclosed partial tool before an error is not checked.
        let raw = sse(&[START, tool_start, STOP_0, MESSAGE_DELTA, MESSAGE_STOP]);
        assert_anthropic_sse_contract(&raw);
        let raw = sse(&[START, tool_start, bad_delta, ERROR]);
        assert_anthropic_sse_contract(&raw);
    }

    #[test]
    fn contract_rejects_event_after_message_stop() {
        let raw = sse(&[START, MESSAGE_DELTA, MESSAGE_STOP, TEXT_START_0]);
        expect_violation(&raw, "5", 3);

        let raw = sse(&[START, MESSAGE_DELTA, MESSAGE_STOP, MESSAGE_STOP]);
        expect_violation(&raw, "5", 3);

        let raw = sse(&[START, MESSAGE_DELTA, MESSAGE_DELTA, MESSAGE_STOP]);
        expect_violation(&raw, "5", 2);

        let raw = sse(&[START, TEXT_START_0, STOP_0]);
        expect_violation(&raw, "5", 2);
    }

    #[test]
    fn contract_rejects_event_name_mismatch() {
        let raw = format!(
            "event: message_start\ndata: {START}\n\nevent: content_block_stop\ndata: {MESSAGE_DELTA}\n\nevent: message_stop\ndata: {MESSAGE_STOP}\n\n"
        );
        expect_violation(&raw, "7", 1);
    }

    #[test]
    fn contract_accepts_error_terminal_without_message_start() {
        let raw = sse(&[ERROR]);
        assert_anthropic_sse_contract(&raw);

        // Open blocks are allowed before the error.
        let raw = sse(&[START, TEXT_START_0, TEXT_DELTA_0, ERROR]);
        assert_anthropic_sse_contract(&raw);
    }

    #[test]
    fn contract_rejects_errored_stream_shape_violations() {
        let raw = sse(&[START, ERROR, TEXT_START_0]);
        expect_violation(&raw, "E1", 2);

        let raw = sse(&[START, ERROR, ERROR]);
        expect_violation(&raw, "E1", 2);

        let raw = sse(&[START, MESSAGE_DELTA, MESSAGE_STOP, ERROR]);
        expect_violation(&raw, "E3", 2);
    }
}

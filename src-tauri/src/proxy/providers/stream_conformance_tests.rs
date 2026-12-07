//! Cross-converter streaming conformance harness.
//!
//! Every SSE stream converter is driven over a shared fixture corpus, once per
//! chunking produced by [`rechunk_variants`]. For each fixture the converter's
//! output must be byte-identical whatever the upstream chunk boundaries were
//! (after normalizing Gemini's synthesized tool-call ids, the only random part
//! of any output), and it must satisfy the downstream protocol's lifecycle
//! invariants ([`assert_anthropic_lifecycle`] / [`assert_responses_lifecycle`]).
//!
//! Fixtures must pass on the current code. A streaming fix adds its regression
//! fixture to the corpus of the converter it touches, and pins the stream's
//! shape (block / item kinds and ending) in
//! [`regression_fixtures_keep_their_outcome`] when the lifecycle checkers alone
//! would accept the regressed output.

use super::sse_aggregate::chat_sse_to_response_value;
use super::streaming::create_anthropic_sse_stream;
use super::streaming_codex_anthropic::create_responses_sse_stream_from_anthropic;
use super::streaming_codex_chat::create_responses_sse_stream_from_chat;
use super::streaming_gemini::create_anthropic_sse_stream_from_gemini;
use super::streaming_responses::create_anthropic_sse_stream_from_responses;
use super::transform_gemini::SYNTHESIZED_ID_PREFIX;
use crate::proxy::sse::{strip_sse_field, take_sse_block};
use bytes::Bytes;
use futures::stream::{self, Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};

/// Fixtures up to this size are split at every offset.
const EXHAUSTIVE_SPLIT_MAX_BYTES: usize = 512;
/// Upper bound on 2-way split offsets for larger fixtures.
const MAX_SAMPLED_SPLITS: usize = 128;
/// Keeps the number of converter runs (and the test's run time) bounded.
const MAX_FIXTURE_BYTES: usize = 1536;

struct Fixture {
    name: &'static str,
    body: &'static str,
}

// ---------------------------------------------------------------------------
// Converter drivers
// ---------------------------------------------------------------------------

fn upstream(chunks: Vec<Bytes>) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    stream::iter(chunks.into_iter().map(Ok))
}

fn drain(converted: impl Stream<Item = Result<Bytes, std::io::Error>>) -> String {
    let bytes = futures::executor::block_on(async move {
        let mut converted = std::pin::pin!(converted);
        let mut out = Vec::new();
        while let Some(item) = converted.next().await {
            out.extend_from_slice(&item.expect("converter yielded an I/O error"));
        }
        out
    });
    let text = String::from_utf8(bytes).expect("converter output is not valid UTF-8");
    normalize_synthesized_ids(&text)
}

fn chat_to_anthropic(chunks: Vec<Bytes>) -> String {
    drain(create_anthropic_sse_stream(upstream(chunks)))
}

fn responses_to_anthropic(chunks: Vec<Bytes>) -> String {
    drain(create_anthropic_sse_stream_from_responses(upstream(chunks)))
}

fn gemini_to_anthropic(chunks: Vec<Bytes>) -> String {
    drain(create_anthropic_sse_stream_from_gemini(
        upstream(chunks),
        None,
        None,
        None,
        None,
    ))
}

fn chat_to_responses(chunks: Vec<Bytes>) -> String {
    drain(create_responses_sse_stream_from_chat(upstream(chunks)))
}

fn anthropic_to_responses(chunks: Vec<Bytes>) -> String {
    drain(create_responses_sse_stream_from_anthropic(upstream(chunks)))
}

/// Replaces every Gemini synthesized tool-call id (prefix + random hex) with
/// the prefix plus its order of first appearance, so outputs compare equal
/// across runs while distinct ids stay distinct.
fn normalize_synthesized_ids(output: &str) -> String {
    let mut normalized = String::with_capacity(output.len());
    let mut seen: Vec<&str> = Vec::new();
    let mut rest = output;
    while let Some(position) = rest.find(SYNTHESIZED_ID_PREFIX) {
        let after_prefix = &rest[position + SYNTHESIZED_ID_PREFIX.len()..];
        let id_len = after_prefix
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        let id = &after_prefix[..id_len];
        let ordinal = match seen.iter().position(|known| *known == id) {
            Some(ordinal) => ordinal,
            None => {
                seen.push(id);
                seen.len() - 1
            }
        };
        normalized.push_str(&rest[..position]);
        normalized.push_str(SYNTHESIZED_ID_PREFIX);
        normalized.push_str(&ordinal.to_string());
        rest = &after_prefix[id_len..];
    }
    normalized.push_str(rest);
    normalized
}

// ---------------------------------------------------------------------------
// Rechunking
// ---------------------------------------------------------------------------

/// Returns the chunkings every converter must treat identically: the whole
/// body as one chunk, one chunk per byte, and 2-way splits. Bodies up to
/// [`EXHAUSTIVE_SPLIT_MAX_BYTES`] are split at every offset; larger ones at a
/// deterministic set of at most [`MAX_SAMPLED_SPLITS`] offsets that always
/// contains every offset inside a multi-byte UTF-8 character and the offsets
/// around each `\n\n` / `\r\n\r\n` delimiter, topped up with evenly spaced
/// offsets.
fn rechunk_variants(bytes: &[u8]) -> Vec<Vec<Bytes>> {
    let mut variants = vec![
        vec![Bytes::copy_from_slice(bytes)],
        bytes
            .iter()
            .map(|b| Bytes::copy_from_slice(&[*b]))
            .collect(),
    ];
    for offset in split_offsets(bytes) {
        variants.push(vec![
            Bytes::copy_from_slice(&bytes[..offset]),
            Bytes::copy_from_slice(&bytes[offset..]),
        ]);
    }
    variants
}

fn split_offsets(bytes: &[u8]) -> BTreeSet<usize> {
    let len = bytes.len();
    if len <= EXHAUSTIVE_SPLIT_MAX_BYTES {
        return (1..len).collect();
    }

    let mut offsets = BTreeSet::new();
    // Splitting right before a continuation byte cuts a character in two.
    for (offset, byte) in bytes.iter().enumerate() {
        if byte & 0b1100_0000 == 0b1000_0000 {
            offsets.insert(offset);
        }
    }
    for delimiter in [&b"\r\n\r\n"[..], &b"\n\n"[..]] {
        for (position, window) in bytes.windows(delimiter.len()).enumerate() {
            if window == delimiter {
                let first = position.saturating_sub(1);
                let last = position + delimiter.len() + 1;
                offsets.extend((first..=last).filter(|offset| (1..len).contains(offset)));
            }
        }
    }
    assert!(
        offsets.len() <= MAX_SAMPLED_SPLITS,
        "fixture has {} mandatory split offsets (limit {MAX_SAMPLED_SPLITS}); make it smaller",
        offsets.len()
    );

    let spare = MAX_SAMPLED_SPLITS - offsets.len();
    for step in 1..=spare {
        offsets.insert(step * len / (spare + 1));
    }
    offsets.retain(|offset| (1..len).contains(offset));
    offsets
}

fn describe_chunking(chunks: &[Bytes]) -> String {
    match chunks {
        [_] => "a single chunk".to_string(),
        [first, _] => format!("a split at byte {}", first.len()),
        _ => format!("{} one-byte chunks", chunks.len()),
    }
}

// ---------------------------------------------------------------------------
// SSE output parsing and lifecycle checkers
// ---------------------------------------------------------------------------

fn parse_sse_events(output: &str) -> Result<Vec<Value>, String> {
    let mut buffer = output.to_string();
    let mut events = Vec::new();
    while let Some(block) = take_sse_block(&mut buffer) {
        if block.trim().is_empty() {
            continue;
        }
        let mut event_name = None;
        let mut data_lines = Vec::new();
        for line in block.lines() {
            if let Some(name) = strip_sse_field(line, "event") {
                event_name = Some(name.trim().to_string());
            } else if let Some(data) = strip_sse_field(line, "data") {
                data_lines.push(data);
            }
        }
        let data = data_lines.join("\n");
        let event: Value = serde_json::from_str(&data)
            .map_err(|error| format!("SSE block without a JSON payload ({error}): {block:?}"))?;
        let event_type = event_type(&event);
        if let Some(name) = event_name {
            if name != event_type {
                return Err(format!(
                    "SSE event name {name:?} does not match payload type {event_type:?}"
                ));
            }
        }
        events.push(event);
    }
    if !buffer.trim().is_empty() {
        return Err(format!(
            "output ends with an unterminated block: {buffer:?}"
        ));
    }
    Ok(events)
}

fn event_type(event: &Value) -> &str {
    event.get("type").and_then(Value::as_str).unwrap_or("")
}

fn u64_field(event: &Value, field: &str, position: usize) -> Result<u64, String> {
    event.get(field).and_then(Value::as_u64).ok_or_else(|| {
        format!(
            "event #{position} ({}) has no numeric {field}",
            event_type(event)
        )
    })
}

/// Panics unless `events` is a well-formed Anthropic Messages stream: either a
/// lone `error` event, or `message_start` first; `content_block_start` indices
/// contiguous from 0 and strictly increasing; deltas only into started,
/// unstopped blocks and of the block's kind; every block stopped before the
/// single `message_delta`; `message_stop` last. A stream may instead end with
/// an `error` event, with nothing after it.
fn assert_anthropic_lifecycle(events: &[Value]) {
    if let Err(violation) = check_anthropic_lifecycle(events) {
        panic!("Anthropic lifecycle violation: {violation}");
    }
}

fn check_anthropic_lifecycle(events: &[Value]) -> Result<(), String> {
    match events {
        [] => return Err("stream produced no events".to_string()),
        [only] if event_type(only) == "error" => return Ok(()),
        [first, ..] if event_type(first) != "message_start" => {
            return Err(format!(
                "first event is {:?}, expected message_start",
                event_type(first)
            ));
        }
        _ => {}
    }

    let last = events.len() - 1;
    // Position in this list is the block index (indices are contiguous).
    let mut blocks: Vec<(String, bool)> = Vec::new();
    let mut message_delta_seen = false;

    for (position, event) in events.iter().enumerate().skip(1) {
        match event_type(event) {
            "ping" => {}
            "message_start" => return Err(format!("duplicate message_start at #{position}")),
            "content_block_start" => {
                if message_delta_seen {
                    return Err(format!(
                        "content_block_start at #{position} after message_delta"
                    ));
                }
                let index = u64_field(event, "index", position)?;
                if index != blocks.len() as u64 {
                    return Err(format!(
                        "content_block_start index {index} at #{position}, expected {}: \
                         indices must be contiguous from 0 and strictly increasing",
                        blocks.len()
                    ));
                }
                let block_type = event
                    .pointer("/content_block/type")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("content_block_start at #{position} has no type"))?;
                blocks.push((block_type.to_string(), false));
            }
            "content_block_delta" => {
                let index = u64_field(event, "index", position)?;
                let Some((block_type, stopped)) = blocks.get(index as usize) else {
                    return Err(format!(
                        "content_block_delta at #{position} targets block {index}, which was never started"
                    ));
                };
                if *stopped {
                    return Err(format!(
                        "content_block_delta at #{position} targets block {index} after its content_block_stop"
                    ));
                }
                let delta_type = event
                    .pointer("/delta/type")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let expected_block = match delta_type {
                    "text_delta" => "text",
                    "thinking_delta" | "signature_delta" => "thinking",
                    "input_json_delta" => "tool_use",
                    other => {
                        return Err(format!(
                            "content_block_delta at #{position} has unknown delta type {other:?}"
                        ));
                    }
                };
                if block_type != expected_block {
                    return Err(format!(
                        "{delta_type} at #{position} targets {block_type:?} block {index}"
                    ));
                }
            }
            "content_block_stop" => {
                let index = u64_field(event, "index", position)?;
                match blocks.get_mut(index as usize) {
                    None => {
                        return Err(format!(
                            "content_block_stop at #{position} for block {index}, which was never started"
                        ));
                    }
                    Some((_, true)) => {
                        return Err(format!(
                            "content_block_stop at #{position} for block {index}, which is already stopped"
                        ));
                    }
                    Some((_, stopped)) => *stopped = true,
                }
            }
            "message_delta" => {
                if message_delta_seen {
                    return Err(format!("second message_delta at #{position}"));
                }
                let open: Vec<usize> = blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, stopped))| !stopped)
                    .map(|(index, _)| index)
                    .collect();
                if !open.is_empty() {
                    return Err(format!(
                        "message_delta at #{position} while blocks {open:?} are still open"
                    ));
                }
                message_delta_seen = true;
            }
            "message_stop" => {
                if !message_delta_seen {
                    return Err(format!("message_stop at #{position} without message_delta"));
                }
                if position != last {
                    return Err(format!("events follow message_stop at #{position}"));
                }
            }
            "error" => {
                if position != last {
                    return Err(format!("events follow the error event at #{position}"));
                }
            }
            other => return Err(format!("unknown event type {other:?} at #{position}")),
        }
    }

    match event_type(&events[last]) {
        "message_stop" | "error" => Ok(()),
        other => Err(format!(
            "stream ends with {other:?}, expected message_stop or error"
        )),
    }
}

/// Panics unless `events` is a well-formed Responses stream: `response.created`
/// first; `output_index` values of `response.output_item.added` unique; every
/// added item gets a matching `response.output_item.done`; events scoped to an
/// item only target an added, not yet done item; exactly one of
/// `response.completed` / `response.incomplete` / `response.failed`, last.
/// After `response.failed`, items may be left without their done event.
fn assert_responses_lifecycle(events: &[Value]) {
    if let Err(violation) = check_responses_lifecycle(events) {
        panic!("Responses lifecycle violation: {violation}");
    }
}

fn check_responses_lifecycle(events: &[Value]) -> Result<(), String> {
    let Some(first) = events.first() else {
        return Err("stream produced no events".to_string());
    };
    if event_type(first) != "response.created" {
        return Err(format!(
            "first event is {:?}, expected response.created",
            event_type(first)
        ));
    }

    let mut added: HashSet<u64> = HashSet::new();
    let mut open: BTreeSet<u64> = BTreeSet::new();
    let mut terminal: Option<&str> = None;

    for (position, event) in events.iter().enumerate().skip(1) {
        let kind = event_type(event);
        if let Some(terminal) = terminal {
            return Err(format!("{kind:?} at #{position} after {terminal}"));
        }
        match kind {
            "response.created" => return Err(format!("duplicate response.created at #{position}")),
            "response.output_item.added" => {
                let index = u64_field(event, "output_index", position)?;
                if !added.insert(index) {
                    return Err(format!(
                        "output_index {index} added a second time at #{position}"
                    ));
                }
                open.insert(index);
            }
            "response.output_item.done" => {
                let index = u64_field(event, "output_index", position)?;
                if !open.remove(&index) {
                    return Err(format!(
                        "response.output_item.done at #{position} for output_index {index}, \
                         which is not an open item"
                    ));
                }
            }
            "response.completed" | "response.incomplete" | "response.failed" => {
                terminal = Some(kind);
            }
            _ => {
                if let Some(index) = event.get("output_index").and_then(Value::as_u64) {
                    if !open.contains(&index) {
                        return Err(format!(
                            "{kind:?} at #{position} targets output_index {index}, \
                             which is not an open item"
                        ));
                    }
                }
            }
        }
    }

    match terminal {
        None => Err(format!(
            "stream ends with {:?} and has no response.completed / response.incomplete / response.failed",
            event_type(&events[events.len() - 1])
        )),
        Some("response.failed") => Ok(()),
        Some(_) if !open.is_empty() => Err(format!(
            "output items {open:?} were added but never done"
        )),
        Some(_) => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

fn assert_conformance(
    converter: &str,
    convert: fn(Vec<Bytes>) -> String,
    check: fn(&[Value]) -> Result<(), String>,
    fixtures: &[Fixture],
) {
    for fixture in fixtures {
        let bytes = fixture.body.as_bytes();
        assert!(
            bytes.len() <= MAX_FIXTURE_BYTES,
            "{converter} / {}: fixture is {} bytes, limit {MAX_FIXTURE_BYTES}",
            fixture.name,
            bytes.len()
        );

        let mut variants = rechunk_variants(bytes).into_iter();
        let single_chunk = variants.next().expect("single-chunk variant");
        let baseline = convert(single_chunk);
        let events = parse_sse_events(&baseline).unwrap_or_else(|error| {
            panic!(
                "{converter} / {}: malformed SSE output: {error}\n{baseline}",
                fixture.name
            )
        });
        if let Err(violation) = check(&events) {
            panic!(
                "{converter} / {}: {violation}\n--- output ---\n{baseline}",
                fixture.name
            );
        }

        for chunks in variants {
            let chunking = describe_chunking(&chunks);
            let output = convert(chunks);
            assert_eq!(
                output, baseline,
                "{converter} / {}: output for {chunking} differs from the single-chunk output",
                fixture.name
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Fixture corpus
// ---------------------------------------------------------------------------

/// OpenAI Chat Completions streams with at most one tool-call slot. Shared by
/// both Chat converters.
const CHAT_FIXTURES: &[Fixture] = &[
    Fixture {
        name: "chat_plain_text_with_usage_tail",
        body: concat!(
            r#"data: {"id":"chatcmpl_t","model":"gpt-4o","choices":[{"index":0,"delta":{"role":"assistant","content":"Hello"}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_t","model":"gpt-4o","choices":[{"index":0,"delta":{"content":", world!"}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_t","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_t","model":"gpt-4o","choices":[],"usage":{"prompt_tokens":9,"completion_tokens":3,"total_tokens":12}}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_reasoning_then_text",
        body: concat!(
            r#"data: {"id":"chatcmpl_r","model":"deepseek-reasoner","choices":[{"index":0,"delta":{"reasoning_content":"Compare both. "}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_r","model":"deepseek-reasoner","choices":[{"index":0,"delta":{"reasoning_content":"Pick the smaller."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_r","model":"deepseek-reasoner","choices":[{"index":0,"delta":{"content":"The answer is 3."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_r","model":"deepseek-reasoner","choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":11,"total_tokens":31}}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_text_then_tool",
        body: concat!(
            r#"data: {"id":"chatcmpl_c","model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Checking the weather."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_c","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_w","type":"function","function":{"name":"get_weather","arguments":""}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_c","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"city\":"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_c","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"Paris\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_c","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":30,"completion_tokens":12,"total_tokens":42}}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_tool_arguments_multibyte",
        body: concat!(
            r#"data: {"id":"chatcmpl_m","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_m","type":"function","function":{"name":"note","arguments":"{\"city\":\"東"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_m","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"京\",\"sky\":\"雨🌧\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_m","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":15,"completion_tokens":9,"total_tokens":24}}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_crlf_multibyte_text",
        body: concat!(
            r#"data: {"id":"chatcmpl_x","model":"gpt-4o","choices":[{"index":0,"delta":{"role":"assistant","content":"你好"}}]}"#,
            "\r\n\r\n",
            r#"data: {"id":"chatcmpl_x","model":"gpt-4o","choices":[{"index":0,"delta":{"content":"，世界 👋"}}]}"#,
            "\r\n\r\n",
            r#"data: {"id":"chatcmpl_x","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":4,"total_tokens":9}}"#,
            "\r\n\r\n",
            "data: [DONE]\r\n\r\n",
        ),
    },
    Fixture {
        name: "chat_inline_think_tags",
        body: concat!(
            r#"data: {"id":"chatcmpl_i","model":"qwen3","choices":[{"index":0,"delta":{"content":"<think>Plan the"}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_i","model":"qwen3","choices":[{"index":0,"delta":{"content":" reply.</think>Done."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_i","model":"qwen3","choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":8,"total_tokens":14}}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_message_snapshot_object_form_tool_arguments",
        body: concat!(
            r#"data: {"id":"chatcmpl_s","model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"checking","tool_calls":[{"id":"call_1","type":"function","function":{"name":"get_weather","arguments":{"city":"SF"}}}]},"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_mid_stream_error_after_text",
        body: concat!(
            r#"data: {"id":"chatcmpl_e","model":"gpt-4o","choices":[{"index":0,"delta":{"role":"assistant","content":"Partial"}}]}"#,
            "\n\n",
            r#"data: {"error":{"message":"upstream overloaded","type":"server_error"}}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "chat_finish_reason_error",
        body: concat!(
            r#"data: {"id":"chatcmpl_f","model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Partial"}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_f","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"error"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_done_without_finish_reason_after_text_and_tool",
        body: concat!(
            r#"data: {"id":"chatcmpl_d","model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Listing."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_d","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_d","type":"function","function":{"name":"run","arguments":"{\"cmd\":\"ls\"}"}}]}}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_reasoning_null_empty_variants",
        body: concat!(
            r#"data: {"id":"chatcmpl_n","model":"kimi","choices":[{"index":0,"delta":{"role":"assistant","reasoning_content":null}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_n","model":"kimi","choices":[{"index":0,"delta":{"reasoning_content":"","reasoning":"Think."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_n","model":"kimi","choices":[{"index":0,"delta":{"content":"Answer."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_n","model":"kimi","choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":3.0,"completion_tokens":null,"total_tokens":3}}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_inline_think_tag_split_across_deltas",
        body: concat!(
            r#"data: {"id":"chatcmpl_k","model":"qwen3","choices":[{"index":0,"delta":{"content":"<thi"}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_k","model":"qwen3","choices":[{"index":0,"delta":{"content":"nk>Plan.</th"}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_k","model":"qwen3","choices":[{"index":0,"delta":{"content":"ink>\n\nDone."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_k","model":"qwen3","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
];

/// Chat streams with several tool-call slots. The Chat→Anthropic converter
/// does not yet start tool_use blocks in index order (PXT-04).
const CHAT_MULTI_TOOL_FIXTURES: &[Fixture] = &[
    Fixture {
        name: "chat_text_then_parallel_tools",
        body: concat!(
            r#"data: {"id":"chatcmpl_p","model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Two lookups."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_p","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"lookup","arguments":""}},{"index":1,"id":"call_b","type":"function","function":{"name":"lookup","arguments":""}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_p","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"function":{"arguments":"{\"q\":\"b\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_p","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"q\":\"a\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_p","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_parallel_tools_identity_after_arguments",
        body: concat!(
            r#"data: {"id":"chatcmpl_o","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"q\":"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_o","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"call_b","type":"function","function":{"name":"lookup","arguments":"{\"q\":\"b\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_o","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"lookup","arguments":"\"a\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_o","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    Fixture {
        name: "chat_message_snapshot_two_tools",
        body: concat!(
            r#"data: {"id":"chatcmpl_s2","model":"gpt-4o","choices":[{"index":0,"message":{"role":"assistant","content":"Two lookups.","tool_calls":[{"id":"call_a","type":"function","function":{"name":"lookup","arguments":"{\"q\":\"a\"}"}},{"id":"call_b","type":"function","function":{"name":"lookup","arguments":"{\"q\":\"b\"}"}}]},"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    // PXT2-03: relays that omit `index` must not merge parallel calls into one slot.
    Fixture {
        name: "chat_index_less_parallel_tools",
        body: concat!(
            r#"data: {"id":"chatcmpl_il","model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Two lookups."}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_il","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_a","type":"function","function":{"name":"lookup","arguments":"{\"q\":\"a\"}"}},{"id":"call_b","type":"function","function":{"name":"lookup","arguments":"{\"q\":\"b\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_il","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
    // PXT-01: index-less calls in separate deltas, each continued by id or by an
    // id-less fragment, stay separate in the stream and in the non-stream fallback.
    Fixture {
        name: "chat_index_less_tools_across_deltas",
        body: concat!(
            r#"data: {"id":"chatcmpl_ix","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_a","type":"function","function":{"name":"lookup","arguments":"{\"q\":"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_ix","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"function":{"arguments":"\"a\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_ix","model":"gpt-4o","choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_b","type":"function","function":{"name":"lookup","arguments":"{\"q\":\"b\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"id":"chatcmpl_ix","model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n",
        ),
    },
];

const RESPONSES_FIXTURES: &[Fixture] = &[
    Fixture {
        name: "responses_plain_text",
        body: concat!(
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_t","model":"gpt-5","usage":{"input_tokens":9,"output_tokens":0}}}"#,
            "\n\n",
            "event: response.output_item.added\n",
            r#"data: {"type":"response.output_item.added","output_index":0,"item":{"id":"msg_t","type":"message","role":"assistant","content":[]}}"#,
            "\n\n",
            "event: response.content_part.added\n",
            r#"data: {"type":"response.content_part.added","item_id":"msg_t","output_index":0,"content_index":0,"part":{"type":"output_text","text":""}}"#,
            "\n\n",
            "event: response.output_text.delta\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_t","output_index":0,"content_index":0,"delta":"Hello"}"#,
            "\n\n",
            "event: response.output_text.delta\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_t","output_index":0,"content_index":0,"delta":", world!"}"#,
            "\n\n",
            "event: response.output_item.done\n",
            r#"data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg_t","type":"message","role":"assistant","content":[{"type":"output_text","text":"Hello, world!"}]}}"#,
            "\n\n",
            "event: response.completed\n",
            r#"data: {"type":"response.completed","response":{"id":"resp_t","status":"completed","usage":{"input_tokens":9,"output_tokens":3}}}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "responses_reasoning_then_text",
        body: concat!(
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_r","model":"gpt-5"}}"#,
            "\n\n",
            "event: response.output_item.added\n",
            r#"data: {"type":"response.output_item.added","output_index":0,"item":{"id":"rs_1","type":"reasoning","summary":[]}}"#,
            "\n\n",
            "event: response.reasoning_summary_text.delta\n",
            r#"data: {"type":"response.reasoning_summary_text.delta","item_id":"rs_1","output_index":0,"summary_index":0,"delta":"Weigh both."}"#,
            "\n\n",
            "event: response.output_item.done\n",
            r#"data: {"type":"response.output_item.done","output_index":0,"item":{"id":"rs_1","type":"reasoning","summary":[{"type":"summary_text","text":"Weigh both."}],"encrypted_content":"opaque"}}"#,
            "\n\n",
            "event: response.output_text.delta\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_r","output_index":1,"content_index":0,"delta":"Pick B."}"#,
            "\n\n",
            "event: response.completed\n",
            r#"data: {"type":"response.completed","response":{"id":"resp_r","status":"completed","usage":{"input_tokens":12,"output_tokens":5}}}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "responses_text_then_parallel_tools",
        body: concat!(
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_p","model":"gpt-5"}}"#,
            "\n\n",
            "event: response.output_text.delta\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_p","output_index":0,"delta":"Two lookups."}"#,
            "\n\n",
            "event: response.output_item.added\n",
            r#"data: {"type":"response.output_item.added","output_index":1,"item":{"id":"fc_a","type":"function_call","call_id":"call_a","name":"lookup"}}"#,
            "\n\n",
            "event: response.output_item.added\n",
            r#"data: {"type":"response.output_item.added","output_index":2,"item":{"id":"fc_b","type":"function_call","call_id":"call_b","name":"lookup"}}"#,
            "\n\n",
            "event: response.function_call_arguments.delta\n",
            r#"data: {"type":"response.function_call_arguments.delta","item_id":"fc_b","output_index":2,"delta":"{\"q\":\"b\"}"}"#,
            "\n\n",
            "event: response.function_call_arguments.delta\n",
            r#"data: {"type":"response.function_call_arguments.delta","item_id":"fc_a","output_index":1,"delta":"{\"q\":\"a\"}"}"#,
            "\n\n",
            "event: response.function_call_arguments.done\n",
            r#"data: {"type":"response.function_call_arguments.done","item_id":"fc_a","output_index":1}"#,
            "\n\n",
            "event: response.function_call_arguments.done\n",
            r#"data: {"type":"response.function_call_arguments.done","item_id":"fc_b","output_index":2}"#,
            "\n\n",
            "event: response.completed\n",
            r#"data: {"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":8,"output_tokens":6}}}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "responses_tool_arguments_multibyte",
        body: concat!(
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_m","model":"gpt-5"}}"#,
            "\n\n",
            "event: response.output_item.added\n",
            r#"data: {"type":"response.output_item.added","output_index":0,"item":{"id":"fc_m","type":"function_call","call_id":"call_m","name":"note"}}"#,
            "\n\n",
            "event: response.function_call_arguments.delta\n",
            r#"data: {"type":"response.function_call_arguments.delta","item_id":"fc_m","output_index":0,"delta":"{\"city\":\"東"}"#,
            "\n\n",
            "event: response.function_call_arguments.delta\n",
            r#"data: {"type":"response.function_call_arguments.delta","item_id":"fc_m","output_index":0,"delta":"京\",\"sky\":\"雨🌧\"}"}"#,
            "\n\n",
            "event: response.function_call_arguments.done\n",
            r#"data: {"type":"response.function_call_arguments.done","item_id":"fc_m","output_index":0}"#,
            "\n\n",
            "event: response.completed\n",
            r#"data: {"type":"response.completed","response":{"status":"completed"}}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "responses_crlf_multibyte_text",
        body: concat!(
            "event: response.created\r\n",
            r#"data: {"type":"response.created","response":{"id":"resp_x","model":"gpt-5"}}"#,
            "\r\n\r\n",
            "event: response.output_text.delta\r\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_x","output_index":0,"delta":"你好"}"#,
            "\r\n\r\n",
            "event: response.output_text.delta\r\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_x","output_index":0,"delta":"，世界 👋"}"#,
            "\r\n\r\n",
            "event: response.completed\r\n",
            r#"data: {"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":4,"output_tokens":4}}}"#,
            "\r\n\r\n",
        ),
    },
    Fixture {
        name: "responses_failed_after_text",
        body: concat!(
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_f","model":"gpt-5"}}"#,
            "\n\n",
            "event: response.output_text.delta\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_f","output_index":0,"delta":"Partial"}"#,
            "\n\n",
            "event: response.failed\n",
            r#"data: {"type":"response.failed","response":{"status":"failed","error":{"type":"server_error","message":"backend exploded"}}}"#,
            "\n\n",
        ),
    },
    // PXT2-R1: response.incomplete is a terminal event (max_output_tokens), not a
    // stream that never completed.
    Fixture {
        name: "responses_incomplete_max_output_tokens",
        body: concat!(
            "event: response.created\n",
            r#"data: {"type":"response.created","response":{"id":"resp_i","model":"gpt-5"}}"#,
            "\n\n",
            "event: response.output_text.delta\n",
            r#"data: {"type":"response.output_text.delta","item_id":"msg_i","output_index":0,"content_index":0,"delta":"Cut off mid"}"#,
            "\n\n",
            "event: response.output_item.done\n",
            r#"data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg_i","type":"message","role":"assistant","content":[{"type":"output_text","text":"Cut off mid"}]}}"#,
            "\n\n",
            "event: response.incomplete\n",
            r#"data: {"type":"response.incomplete","response":{"id":"resp_i","status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"usage":{"input_tokens":7,"output_tokens":4}}}"#,
            "\n\n",
        ),
    },
];

const GEMINI_FIXTURES: &[Fixture] = &[
    Fixture {
        name: "gemini_plain_text",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Hello"}]}}],"responseId":"gem_t","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":", world!"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":3,"totalTokenCount":10},"responseId":"gem_t","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_thought_then_text",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Weigh both options.","thought":true}]}}],"responseId":"gem_r","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Pick B.","thoughtSignature":"c2lnLXRleHQ="}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":12,"candidatesTokenCount":4,"thoughtsTokenCount":6,"totalTokenCount":22},"responseId":"gem_r","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_text_then_parallel_tools_without_ids",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Two lookups."}]}}],"responseId":"gem_p","modelVersion":"gemini-2.5-flash"}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"name":"lookup","args":{"q":"a"}}},{"functionCall":{"name":"lookup","args":{"q":"b"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":9,"totalTokenCount":29},"responseId":"gem_p","modelVersion":"gemini-2.5-flash"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_tool_arguments_multibyte",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"id":"call_m","name":"note","args":{"city":"東京","sky":"雨🌧"}},"thoughtSignature":"c2lnLXRvb2w="}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":15,"candidatesTokenCount":9,"totalTokenCount":24},"responseId":"gem_m","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_crlf_cumulative_multibyte_text",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"你好"}]}}],"responseId":"gem_x","modelVersion":"gemini-2.5-pro"}"#,
            "\r\n\r\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"你好，世界 👋"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":4,"candidatesTokenCount":4,"totalTokenCount":8},"responseId":"gem_x","modelVersion":"gemini-2.5-pro"}"#,
            "\r\n\r\n",
        ),
    },
    Fixture {
        name: "gemini_truncated_text",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Hel"}]}}],"usageMetadata":{"promptTokenCount":4,"totalTokenCount":6},"responseId":"gem_tt","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_inband_error_after_text",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"partial"}]}}],"usageMetadata":{"promptTokenCount":4,"totalTokenCount":6},"responseId":"gem_ie","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
            r#"data: {"error":{"code":429,"status":"RESOURCE_EXHAUSTED","message":"quota"}}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"partial text"}]},"finishReason":"STOP"}],"responseId":"gem_ie","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_final_event_without_trailing_blank_line",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Hello"}]}}],"responseId":"gem_nb","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Hello world"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":4,"candidatesTokenCount":2,"totalTokenCount":6},"responseId":"gem_nb","modelVersion":"gemini-2.5-pro"}"#,
        ),
    },
    Fixture {
        name: "gemini_malformed_function_call",
        body: concat!(
            r#"data: {"candidates":[{"finishReason":"MALFORMED_FUNCTION_CALL"}],"usageMetadata":{"promptTokenCount":4,"totalTokenCount":4},"responseId":"gem_mf","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "gemini_truncated_tool_call",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Running"},{"functionCall":{"id":"call_1","name":"Bash","args":{"command":"ls"}}}]}}],"usageMetadata":{"promptTokenCount":4,"totalTokenCount":6},"responseId":"gem_tc","modelVersion":"gemini-2.5-pro"}"#,
            "\n\n",
        ),
    },
    // PXT2-07: an incremental stream sending parallel id-less calls in
    // separate chunks must not merge the second call into the first.
    Fixture {
        name: "gemini_parallel_tools_in_separate_chunks",
        body: concat!(
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"Two lookups."}]}}],"responseId":"gem_ps","modelVersion":"gemini-2.5-flash"}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"name":"lookup","args":{"q":"a"}}}]}}],"responseId":"gem_ps","modelVersion":"gemini-2.5-flash"}"#,
            "\n\n",
            r#"data: {"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"name":"lookup","args":{"q":"b"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":9,"totalTokenCount":29},"responseId":"gem_ps","modelVersion":"gemini-2.5-flash"}"#,
            "\n\n",
        ),
    },
];

const ANTHROPIC_FIXTURES: &[Fixture] = &[
    Fixture {
        name: "anthropic_plain_text_with_ping",
        body: concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_t","type":"message","role":"assistant","model":"claude-sonnet-4-5","content":[],"usage":{"input_tokens":9,"output_tokens":1}}}"#,
            "\n\n",
            "event: ping\n",
            r#"data: {"type":"ping"}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello, world!"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":3}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "anthropic_thinking_then_text",
        body: concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_r","model":"claude-sonnet-4-5","usage":{"input_tokens":12,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Weigh both."}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"c2ln"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Pick B."}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":1}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":8}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "anthropic_unsigned_thinking_then_text",
        body: concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_u","model":"claude-sonnet-4-5","usage":{"input_tokens":12,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"ok"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":1}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "anthropic_redacted_thinking_without_data",
        body: concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_rd","model":"claude-sonnet-4-5","usage":{"input_tokens":12,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"ok"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":1}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "anthropic_text_then_parallel_tools",
        body: concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_p","model":"claude-sonnet-4-5","usage":{"input_tokens":20,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Two lookups."}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_a","name":"lookup","input":{}}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"q\":\"a\"}"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":1}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_b","name":"lookup","input":{}}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"q\":\"b\"}"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":2}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":30}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "anthropic_tool_arguments_multibyte",
        body: concat!(
            "event: message_start\n",
            r#"data: {"type":"message_start","message":{"id":"msg_m","model":"claude-sonnet-4-5","usage":{"input_tokens":15,"output_tokens":1}}}"#,
            "\n\n",
            "event: content_block_start\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_m","name":"note","input":{}}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"city\":\"東"}}"#,
            "\n\n",
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"京\",\"sky\":\"雨🌧\"}"}}"#,
            "\n\n",
            "event: content_block_stop\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\n\n",
            "event: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}"#,
            "\n\n",
            "event: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
    },
    Fixture {
        name: "anthropic_crlf_multibyte_text",
        body: concat!(
            "event: message_start\r\n",
            r#"data: {"type":"message_start","message":{"id":"msg_x","model":"claude-sonnet-4-5","usage":{"input_tokens":4,"output_tokens":1}}}"#,
            "\r\n\r\n",
            "event: content_block_start\r\n",
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            "\r\n\r\n",
            "event: content_block_delta\r\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"你好，世界 👋"}}"#,
            "\r\n\r\n",
            "event: content_block_stop\r\n",
            r#"data: {"type":"content_block_stop","index":0}"#,
            "\r\n\r\n",
            "event: message_delta\r\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}"#,
            "\r\n\r\n",
            "event: message_stop\r\n",
            r#"data: {"type":"message_stop"}"#,
            "\r\n\r\n",
        ),
    },
];

// ---------------------------------------------------------------------------
// Conformance tests
// ---------------------------------------------------------------------------

#[test]
fn chat_to_anthropic_conforms() {
    assert_conformance(
        "chat→anthropic",
        chat_to_anthropic,
        check_anthropic_lifecycle,
        CHAT_FIXTURES,
    );
}

#[test]
#[ignore = "needs PXT-04"]
fn chat_to_anthropic_multi_tool_conforms() {
    assert_conformance(
        "chat→anthropic",
        chat_to_anthropic,
        check_anthropic_lifecycle,
        CHAT_MULTI_TOOL_FIXTURES,
    );
}

#[test]
fn responses_to_anthropic_conforms() {
    assert_conformance(
        "responses→anthropic",
        responses_to_anthropic,
        check_anthropic_lifecycle,
        RESPONSES_FIXTURES,
    );
}

#[test]
fn gemini_to_anthropic_conforms() {
    assert_conformance(
        "gemini→anthropic",
        gemini_to_anthropic,
        check_anthropic_lifecycle,
        GEMINI_FIXTURES,
    );
}

#[test]
fn chat_to_responses_conforms() {
    assert_conformance(
        "chat→responses",
        chat_to_responses,
        check_responses_lifecycle,
        CHAT_FIXTURES,
    );
    assert_conformance(
        "chat→responses",
        chat_to_responses,
        check_responses_lifecycle,
        CHAT_MULTI_TOOL_FIXTURES,
    );
}

#[test]
fn anthropic_to_responses_conforms() {
    assert_conformance(
        "anthropic→responses",
        anthropic_to_responses,
        check_responses_lifecycle,
        ANTHROPIC_FIXTURES,
    );
}

#[test]
fn every_input_protocol_has_at_least_five_fixtures() {
    for (protocol, fixtures) in [
        ("chat", CHAT_FIXTURES),
        ("responses", RESPONSES_FIXTURES),
        ("gemini", GEMINI_FIXTURES),
        ("anthropic", ANTHROPIC_FIXTURES),
    ] {
        assert!(
            fixtures.len() >= 5,
            "{protocol} has {} fixtures",
            fixtures.len()
        );
    }
}

/// Shape of an Anthropic stream: its content block types in order, then how it
/// ended (`error` or `stop:<stop_reason>`), e.g. `"[thinking+text] stop:end_turn"`.
fn anthropic_outcome(output: &str) -> String {
    let events = parse_sse_events(output).expect("well-formed SSE output");
    let blocks = events
        .iter()
        .filter(|event| event_type(event) == "content_block_start")
        .map(|event| {
            event
                .pointer("/content_block/type")
                .and_then(Value::as_str)
                .unwrap_or("?")
        })
        .collect::<Vec<_>>()
        .join("+");
    let ending = if events.last().map(event_type) == Some("error") {
        "error".to_string()
    } else {
        let stop_reason = events
            .iter()
            .find(|event| event_type(event) == "message_delta")
            .and_then(|event| event.pointer("/delta/stop_reason"))
            .and_then(Value::as_str)
            .unwrap_or("none");
        format!("stop:{stop_reason}")
    };
    format!("[{blocks}] {ending}")
}

/// Shape of a Responses stream: its output item types in order, then the type
/// of its terminal event, e.g. `"[reasoning+message] response.completed"`.
fn responses_outcome(output: &str) -> String {
    let events = parse_sse_events(output).expect("well-formed SSE output");
    let items = events
        .iter()
        .filter(|event| event_type(event) == "response.output_item.added")
        .map(|event| {
            event
                .pointer("/item/type")
                .and_then(Value::as_str)
                .unwrap_or("?")
        })
        .collect::<Vec<_>>()
        .join("+");
    let ending = events.last().map(event_type).unwrap_or_default();
    format!("[{items}] {ending}")
}

/// `(call id, name, arguments)` of every function call in the
/// `response.completed` output of a Responses stream.
fn responses_function_calls(output: &str) -> Vec<(String, String, String)> {
    let events = parse_sse_events(output).expect("well-formed SSE output");
    let completed = events
        .iter()
        .find(|event| event_type(event) == "response.completed")
        .expect("response.completed");
    completed["response"]["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["type"] == "function_call")
        .map(|item| {
            let field = |key: &str| item[key].as_str().unwrap_or_default().to_string();
            (field("call_id"), field("name"), field("arguments"))
        })
        .collect()
}

/// `(id, name, arguments)` of every tool call in an aggregated chat.completion.
fn chat_completion_tool_calls(response: &Value) -> Vec<(String, String, String)> {
    response["choices"][0]["message"]["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|call| {
            let field = |pointer: &str| {
                call.pointer(pointer)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            (
                field("/id"),
                field("/function/name"),
                field("/function/arguments"),
            )
        })
        .collect()
}

/// The non-stream SSE fallback (`chat_sse_to_response_value`, #2234) places
/// tool calls with the same slot rule as the stream converters, so a body
/// yields the same calls whether the client asked for `stream:true` or not.
#[test]
fn chat_sse_aggregator_matches_streamed_tool_calls() {
    for fixture in CHAT_MULTI_TOOL_FIXTURES {
        let aggregated = chat_sse_to_response_value(fixture.body)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        let aggregated_calls = chat_completion_tool_calls(&aggregated);
        let streamed_calls =
            responses_function_calls(&chat_to_responses(vec![Bytes::from_static(
                fixture.body.as_bytes(),
            )]));

        assert_eq!(aggregated_calls, streamed_calls, "{}", fixture.name);
        assert!(aggregated_calls.len() >= 2, "{}", fixture.name);
        for (id, _, arguments) in &aggregated_calls {
            assert!(
                serde_json::from_str::<Value>(arguments).is_ok(),
                "{} / {id}: arguments are not JSON: {arguments}",
                fixture.name
            );
        }
    }
}

fn fixture_body(name: &str) -> &'static str {
    [
        CHAT_FIXTURES,
        CHAT_MULTI_TOOL_FIXTURES,
        RESPONSES_FIXTURES,
        GEMINI_FIXTURES,
        ANTHROPIC_FIXTURES,
    ]
    .iter()
    .flat_map(|fixtures| fixtures.iter())
    .find(|fixture| fixture.name == name)
    .unwrap_or_else(|| panic!("no fixture named {name}"))
    .body
}

fn assert_outcomes(
    converter: &str,
    convert: fn(Vec<Bytes>) -> String,
    outcome: fn(&str) -> String,
    expectations: &[(&str, &str)],
) {
    for (name, expected) in expectations {
        let output = convert(vec![Bytes::from_static(fixture_body(name).as_bytes())]);
        assert_eq!(
            outcome(&output),
            *expected,
            "{converter} / {name}\n--- output ---\n{output}"
        );
    }
}

/// The lifecycle checkers accept any well-formed stream, whether it ends
/// cleanly or with an error, so the shape each streaming fix established
/// (block / item kinds and the ending) is pinned here.
#[test]
fn regression_fixtures_keep_their_outcome() {
    assert_outcomes(
        "chat→anthropic",
        chat_to_anthropic,
        anthropic_outcome,
        &[
            ("chat_mid_stream_error_after_text", "[text] error"),
            ("chat_finish_reason_error", "[text] error"),
            (
                "chat_done_without_finish_reason_after_text_and_tool",
                "[text+tool_use] stop:tool_use",
            ),
            (
                "chat_message_snapshot_object_form_tool_arguments",
                "[text+tool_use] stop:tool_use",
            ),
            (
                "chat_reasoning_null_empty_variants",
                "[thinking+text] stop:end_turn",
            ),
            // The Anthropic bridge passes inline <think> tags through as text.
            (
                "chat_inline_think_tag_split_across_deltas",
                "[text] stop:end_turn",
            ),
            (
                "chat_index_less_parallel_tools",
                "[text+tool_use+tool_use] stop:tool_use",
            ),
            (
                "chat_index_less_tools_across_deltas",
                "[tool_use+tool_use] stop:tool_use",
            ),
        ],
    );
    assert_outcomes(
        "chat→responses",
        chat_to_responses,
        responses_outcome,
        &[
            (
                "chat_mid_stream_error_after_text",
                "[message] response.failed",
            ),
            (
                "chat_done_without_finish_reason_after_text_and_tool",
                "[message+function_call] response.completed",
            ),
            (
                "chat_message_snapshot_object_form_tool_arguments",
                "[message+function_call] response.completed",
            ),
            (
                "chat_message_snapshot_two_tools",
                "[message+function_call+function_call] response.completed",
            ),
            (
                "chat_reasoning_null_empty_variants",
                "[reasoning+message] response.completed",
            ),
            (
                "chat_inline_think_tag_split_across_deltas",
                "[reasoning+message] response.completed",
            ),
            (
                "chat_index_less_parallel_tools",
                "[message+function_call+function_call] response.completed",
            ),
            (
                "chat_index_less_tools_across_deltas",
                "[function_call+function_call] response.completed",
            ),
        ],
    );
    assert_outcomes(
        "responses→anthropic",
        responses_to_anthropic,
        anthropic_outcome,
        &[(
            "responses_incomplete_max_output_tokens",
            "[text] stop:max_tokens",
        )],
    );
    assert_outcomes(
        "gemini→anthropic",
        gemini_to_anthropic,
        anthropic_outcome,
        &[
            ("gemini_truncated_text", "[text] stop:max_tokens"),
            ("gemini_inband_error_after_text", "[text] error"),
            (
                "gemini_final_event_without_trailing_blank_line",
                "[text] stop:end_turn",
            ),
            ("gemini_malformed_function_call", "[] error"),
            ("gemini_truncated_tool_call", "[text] error"),
            (
                "gemini_parallel_tools_in_separate_chunks",
                "[text+tool_use+tool_use] stop:tool_use",
            ),
        ],
    );

    // PXT-02: float / null usage counters must not make the finish chunk
    // undecodable (its usage would silently fall back to zero).
    let output = chat_to_anthropic(vec![Bytes::from_static(
        fixture_body("chat_reasoning_null_empty_variants").as_bytes(),
    )]);
    let input_tokens = parse_sse_events(&output)
        .expect("well-formed SSE output")
        .iter()
        .find(|event| event_type(event) == "message_delta")
        .and_then(|event| event.pointer("/usage/input_tokens"))
        .and_then(Value::as_u64);
    assert_eq!(input_tokens, Some(3), "{output}");

    // PXT2-03: index-less parallel calls keep their own call_id and arguments
    // instead of concatenating both argument objects into one call.
    let output = chat_to_responses(vec![Bytes::from_static(
        fixture_body("chat_index_less_parallel_tools").as_bytes(),
    )]);
    let events = parse_sse_events(&output).expect("well-formed SSE output");
    let calls = events
        .iter()
        .find(|event| event_type(event) == "response.completed")
        .and_then(|event| event.pointer("/response/output"))
        .and_then(Value::as_array)
        .expect("response.completed output")
        .iter()
        .filter(|item| item["type"] == "function_call")
        .map(|item| {
            let arguments = item["arguments"].as_str().unwrap_or_default();
            let arguments: Value = serde_json::from_str(arguments)
                .unwrap_or_else(|err| panic!("arguments {arguments:?} are not JSON: {err}"));
            (item["call_id"].clone(), arguments)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        calls,
        vec![
            (json!("call_a"), json!({"q": "a"})),
            (json!("call_b"), json!({"q": "b"})),
        ],
        "{output}"
    );
}

#[test]
fn gemini_parallel_tool_fixture_exercises_id_normalization() {
    let fixture = GEMINI_FIXTURES
        .iter()
        .find(|fixture| fixture.name == "gemini_text_then_parallel_tools_without_ids")
        .expect("fixture exists");
    let output = gemini_to_anthropic(vec![Bytes::from_static(fixture.body.as_bytes())]);
    assert!(output.contains(&format!("\"id\":\"{SYNTHESIZED_ID_PREFIX}0\"")));
    assert!(output.contains(&format!("\"id\":\"{SYNTHESIZED_ID_PREFIX}1\"")));
}

// ---------------------------------------------------------------------------
// Self-tests of the harness helpers
// ---------------------------------------------------------------------------

#[test]
fn normalize_synthesized_ids_numbers_ids_by_first_appearance() {
    let first = format!("{SYNTHESIZED_ID_PREFIX}0123456789abcdef0123456789abcdef");
    let second = format!("{SYNTHESIZED_ID_PREFIX}fedcba9876543210fedcba9876543210");
    let input = format!(r#"{{"id":"{second}"}} {{"id":"{first}"}} {{"id":"{second}"}}"#);
    assert_eq!(
        normalize_synthesized_ids(&input),
        format!(
            r#"{{"id":"{p}0"}} {{"id":"{p}1"}} {{"id":"{p}0"}}"#,
            p = SYNTHESIZED_ID_PREFIX
        )
    );
}

#[test]
fn rechunk_variants_split_small_bodies_at_every_offset() {
    let body = "data: {\"t\":\"é\"}\n\n".as_bytes();
    let variants = rechunk_variants(body);
    assert_eq!(variants.len(), 2 + (body.len() - 1));
    assert_eq!(variants[0].len(), 1);
    assert_eq!(variants[1].len(), body.len());
    for variant in &variants {
        assert_eq!(variant.concat(), body);
        assert!(variant.iter().all(|chunk| !chunk.is_empty()));
    }
}

#[test]
fn rechunk_variants_sample_large_bodies_including_required_offsets() {
    let mut body = String::new();
    for index in 0..12 {
        body.push_str(&format!(
            "data: {{\"n\":{index},\"t\":\"padding padding padding padding\"}}\n\n"
        ));
    }
    body.push_str("data: {\"t\":\"雨🌧\"}\r\n\r\n");
    let bytes = body.as_bytes();
    assert!(bytes.len() > EXHAUSTIVE_SPLIT_MAX_BYTES);

    let variants = rechunk_variants(bytes);
    let splits: BTreeSet<usize> = variants[2..]
        .iter()
        .map(|variant| {
            assert_eq!(variant.len(), 2);
            assert_eq!(variant.concat(), bytes);
            variant[0].len()
        })
        .collect();
    assert_eq!(splits.len(), variants.len() - 2);
    assert!(splits.len() <= MAX_SAMPLED_SPLITS);
    assert!(splits
        .iter()
        .all(|offset| (1..bytes.len()).contains(offset)));

    for (offset, byte) in bytes.iter().enumerate() {
        if byte & 0b1100_0000 == 0b1000_0000 {
            assert!(
                splits.contains(&offset),
                "missing in-character offset {offset}"
            );
        }
    }
    let first_lf = body.find("\n\n").unwrap();
    let crlf = body.find("\r\n\r\n").unwrap();
    for offset in (first_lf - 1..=first_lf + 3).chain(crlf - 1..=crlf + 5) {
        if offset < bytes.len() {
            assert!(
                splits.contains(&offset),
                "missing delimiter offset {offset}"
            );
        }
    }
    assert_eq!(rechunk_variants(bytes).len(), variants.len());
}

fn valid_anthropic_stream() -> Vec<Value> {
    vec![
        json!({"type":"message_start","message":{"id":"msg","model":"m"}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"t"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"s"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        json!({"type":"ping"}),
        json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t","name":"n"}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"x"}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{}"}}),
        json!({"type":"content_block_stop","index":2}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        json!({"type":"message_stop"}),
    ]
}

#[test]
fn anthropic_checker_accepts_valid_streams() {
    assert_anthropic_lifecycle(&valid_anthropic_stream());
    assert_anthropic_lifecycle(&[json!({"type":"error","error":{"message":"boom"}})]);

    let mut ends_in_error = valid_anthropic_stream()[..3].to_vec();
    ends_in_error.push(json!({"type":"error","error":{"message":"boom"}}));
    assert_anthropic_lifecycle(&ends_in_error);
}

#[test]
#[should_panic(expected = "indices must be contiguous from 0 and strictly increasing")]
fn anthropic_checker_rejects_out_of_order_start() {
    let mut events = valid_anthropic_stream();
    events.swap(5, 7);
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "indices must be contiguous from 0 and strictly increasing")]
fn anthropic_checker_rejects_index_gap() {
    assert_anthropic_lifecycle(&[
        json!({"type":"message_start","message":{}}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
        json!({"type":"message_stop"}),
    ]);
}

#[test]
#[should_panic(expected = "after its content_block_stop")]
fn anthropic_checker_rejects_delta_after_stop() {
    let mut events = valid_anthropic_stream();
    events.insert(
        5,
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"late"}}),
    );
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "which was never started")]
fn anthropic_checker_rejects_delta_before_start() {
    assert_anthropic_lifecycle(&[
        json!({"type":"message_start","message":{}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"x"}}),
    ]);
}

#[test]
#[should_panic(expected = "targets \"text\" block")]
fn anthropic_checker_rejects_mismatched_delta_kind() {
    let mut events = valid_anthropic_stream();
    events[8] = json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{}"}});
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "are still open")]
fn anthropic_checker_rejects_message_delta_with_open_block() {
    let mut events = valid_anthropic_stream();
    events.remove(11);
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "stream ends with \"message_delta\"")]
fn anthropic_checker_rejects_missing_message_stop() {
    let mut events = valid_anthropic_stream();
    events.pop();
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "without message_delta")]
fn anthropic_checker_rejects_bare_message_stop() {
    assert_anthropic_lifecycle(&[
        json!({"type":"message_start","message":{}}),
        json!({"type":"message_stop"}),
    ]);
}

#[test]
#[should_panic(expected = "second message_delta")]
fn anthropic_checker_rejects_duplicate_message_delta() {
    let mut events = valid_anthropic_stream();
    events.insert(
        12,
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
    );
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "events follow the error event")]
fn anthropic_checker_rejects_events_after_error() {
    let mut events = valid_anthropic_stream();
    events.insert(4, json!({"type":"error","error":{"message":"boom"}}));
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "events follow message_stop")]
fn anthropic_checker_rejects_events_after_message_stop() {
    let mut events = valid_anthropic_stream();
    events.push(json!({"type":"ping"}));
    assert_anthropic_lifecycle(&events);
}

#[test]
#[should_panic(expected = "expected message_start")]
fn anthropic_checker_rejects_missing_message_start() {
    let events = valid_anthropic_stream();
    assert_anthropic_lifecycle(&events[1..]);
}

fn valid_responses_stream() -> Vec<Value> {
    vec![
        json!({"type":"response.created","response":{"id":"resp"}}),
        json!({"type":"response.in_progress","response":{"id":"resp"}}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"type":"reasoning"}}),
        json!({"type":"response.output_item.added","output_index":1,"item":{"type":"message"}}),
        json!({"type":"response.output_text.delta","output_index":1,"delta":"x"}),
        json!({"type":"response.output_item.done","output_index":0,"item":{"type":"reasoning"}}),
        json!({"type":"response.output_item.done","output_index":1,"item":{"type":"message"}}),
        json!({"type":"response.completed","response":{"status":"completed"}}),
    ]
}

#[test]
fn responses_checker_accepts_valid_streams() {
    assert_responses_lifecycle(&valid_responses_stream());

    let mut failed_with_open_item = valid_responses_stream()[..5].to_vec();
    failed_with_open_item.push(json!({"type":"response.failed","response":{"status":"failed"}}));
    assert_responses_lifecycle(&failed_with_open_item);
}

#[test]
#[should_panic(expected = "expected response.created")]
fn responses_checker_rejects_missing_created() {
    let events = valid_responses_stream();
    assert_responses_lifecycle(&events[1..]);
}

#[test]
#[should_panic(expected = "added a second time")]
fn responses_checker_rejects_duplicate_output_index() {
    let mut events = valid_responses_stream();
    events[3]["output_index"] = json!(0);
    assert_responses_lifecycle(&events);
}

#[test]
#[should_panic(expected = "were added but never done")]
fn responses_checker_rejects_item_without_done() {
    let mut events = valid_responses_stream();
    events.remove(5);
    assert_responses_lifecycle(&events);
}

#[test]
#[should_panic(expected = "which is not an open item")]
fn responses_checker_rejects_delta_after_item_done() {
    let mut events = valid_responses_stream();
    events.insert(
        7,
        json!({"type":"response.output_text.delta","output_index":1,"delta":"late"}),
    );
    assert_responses_lifecycle(&events);
}

#[test]
#[should_panic(expected = "has no response.completed")]
fn responses_checker_rejects_missing_terminal_event() {
    let mut events = valid_responses_stream();
    events.pop();
    assert_responses_lifecycle(&events);
}

#[test]
#[should_panic(expected = "after response.completed")]
fn responses_checker_rejects_events_after_terminal() {
    let mut events = valid_responses_stream();
    events.push(json!({"type":"response.failed","response":{"status":"failed"}}));
    assert_responses_lifecycle(&events);
}

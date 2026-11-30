//! Canonical stream events and the shared non-stream aggregator (CCS-201).
//!
//! Non-stream aggregation is "stream decoder + collector": an upstream SSE
//! body is split into frames once ([`sse_frames`]), a per-protocol
//! [`StreamDecoder`] turns each frame into [`CanonicalStreamEvent`]s, and the
//! protocol-neutral [`StreamCollector`] folds them into a [`CollectedStream`]
//! that the protocol's encoder renders as one non-stream response.
//!
//! The #2234 fallback rules (C1–C18 in the handler history) live here:
//! decoders own the wire rules (error shapes, truncated residual blocks),
//! the collector owns the accumulation rules (first-wins envelope and
//! finish reason, snapshot override, index-keyed tool calls), and the
//! encoders own the completeness guards.

use super::str_at;
use crate::proxy::error::ProxyError;
use crate::proxy::providers::codex_chat_common::extract_reasoning_field_text;
use crate::proxy::sse::{strip_sse_field, take_sse_block};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One SSE frame of a buffered body that carries at least one `data:` line.
pub(crate) struct SseFrame {
    pub event: String,
    /// `data:` lines joined with `\n` (SSE spec).
    pub data: String,
    /// The unterminated tail of the body: decoders ignore a truncated
    /// (unparsable) residual instead of failing an otherwise complete
    /// aggregation (C2).
    pub residual: bool,
}

/// Splits a buffered SSE body (BOM stripped, `\n\n` or `\r\n\r\n`
/// delimiters, tail without a trailing blank line kept as residual) into
/// frames. Field lines may be indented, matching the sniffer's tolerance (C4).
pub(crate) fn sse_frames(body: &str) -> Vec<SseFrame> {
    let mut buffer = body.trim_start_matches('\u{feff}').to_string();
    let mut frames = Vec::new();
    while let Some(block) = take_sse_block(&mut buffer) {
        frames.extend(parse_frame(&block, false));
    }
    frames.extend(parse_frame(&buffer, true));
    frames
}

fn parse_frame(block: &str, residual: bool) -> Option<SseFrame> {
    let mut event = String::new();
    let mut data_lines: Vec<&str> = Vec::new();
    for line in block.lines() {
        let line = line.trim_start();
        if let Some(evt) = strip_sse_field(line, "event") {
            event = evt.trim().to_string();
        } else if let Some(d) = strip_sse_field(line, "data") {
            data_lines.push(d);
        }
    }
    (!data_lines.is_empty()).then(|| SseFrame {
        event,
        data: data_lines.join("\n"),
        residual,
    })
}

/// Incremental content of the current message.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Delta {
    Text(String),
    Reasoning(String),
    /// Tool-call fragment keyed by its upstream index: `id`/`name` replace
    /// when present, `arguments` is appended.
    ToolCall {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments: Option<String>,
    },
}

/// Protocol-neutral stream event. Values that no canonical field can hold
/// losslessly (usage objects, finish reasons, Responses items) travel as raw
/// JSON passthrough so the encoder reproduces them byte-for-byte.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CanonicalStreamEvent {
    /// Envelope candidates; the first meaningful value of each field wins.
    MessageStart {
        id: Option<Value>,
        created: Option<Value>,
        model: Option<Value>,
    },
    /// A choice payload began; `snapshot` means it is a full message that
    /// replaces everything accumulated so far (fake-stream relays, C3).
    BlockStart {
        snapshot: bool,
    },
    Delta(Delta),
    /// A finished output item (Responses `output_item.done`).
    Item(Value),
    /// Latest non-null usage object.
    Usage(Value),
    /// Finish reason; the first one wins.
    Stop(Value),
    /// The terminal response envelope (Responses `response.completed`).
    Completed(Value),
    /// `[DONE]` marker.
    Done,
    Error(String),
}

/// Upstream SSE frame → canonical events.
pub(crate) trait StreamDecoder {
    fn decode(&mut self, frame: &SseFrame, out: &mut Vec<CanonicalStreamEvent>);
}

/// Accumulated state of one aggregated stream.
#[derive(Debug, Default)]
pub(crate) struct CollectedStream {
    pub id: Value,
    pub created: Value,
    pub model: Value,
    pub text: String,
    pub reasoning: String,
    /// Keyed by upstream index: an attacker-sized index never densifies an
    /// array (C1), and output stays index-ordered.
    pub tool_calls: BTreeMap<usize, ToolCallAccum>,
    pub items: Vec<Value>,
    pub usage: Value,
    pub stop: Value,
    pub completed: Option<Value>,
    pub saw_block: bool,
    pub saw_done: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ToolCallAccum {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// Folds canonical events into a [`CollectedStream`].
pub(crate) struct StreamCollector;

impl StreamCollector {
    /// Runs `decoder` over `body` and collects the events; the first
    /// [`CanonicalStreamEvent::Error`] fails the aggregation.
    pub(crate) fn collect(
        decoder: &mut dyn StreamDecoder,
        body: &str,
    ) -> Result<CollectedStream, ProxyError> {
        let mut state = CollectedStream::default();
        let mut events = Vec::new();
        for frame in sse_frames(body) {
            decoder.decode(&frame, &mut events);
            for event in events.drain(..) {
                state.apply(event)?;
            }
        }
        Ok(state)
    }
}

impl CollectedStream {
    fn apply(&mut self, event: CanonicalStreamEvent) -> Result<(), ProxyError> {
        match event {
            CanonicalStreamEvent::MessageStart { id, created, model } => {
                for (slot, value) in [
                    (&mut self.id, id),
                    (&mut self.created, created),
                    (&mut self.model, model),
                ] {
                    if let (true, Some(value)) = (slot.is_null(), value) {
                        *slot = value;
                    }
                }
            }
            CanonicalStreamEvent::BlockStart { snapshot } => {
                self.saw_block = true;
                if snapshot {
                    self.text.clear();
                    self.reasoning.clear();
                    self.tool_calls.clear();
                }
            }
            CanonicalStreamEvent::Delta(Delta::Text(text)) => self.text.push_str(&text),
            CanonicalStreamEvent::Delta(Delta::Reasoning(text)) => self.reasoning.push_str(&text),
            CanonicalStreamEvent::Delta(Delta::ToolCall {
                index,
                id,
                name,
                arguments,
            }) => {
                let call = self.tool_calls.entry(index).or_default();
                if let Some(id) = id {
                    call.id = id;
                }
                if let Some(name) = name {
                    call.name = name;
                }
                if let Some(arguments) = arguments {
                    call.arguments.push_str(&arguments);
                }
            }
            CanonicalStreamEvent::Item(item) => self.items.push(item),
            CanonicalStreamEvent::Usage(usage) => self.usage = usage,
            CanonicalStreamEvent::Stop(reason) => {
                if self.stop.is_null() {
                    self.stop = reason;
                }
            }
            CanonicalStreamEvent::Completed(response) => self.completed = Some(response),
            CanonicalStreamEvent::Done => self.saw_done = true,
            CanonicalStreamEvent::Error(message) => {
                return Err(ProxyError::TransformError(message))
            }
        }
        Ok(())
    }
}

/// Parses a frame's JSON payload; a malformed strict frame becomes an error
/// event, a malformed residual frame is ignored (C2).
fn parse_payload(
    frame: &SseFrame,
    what: &str,
    out: &mut Vec<CanonicalStreamEvent>,
) -> Option<Value> {
    match serde_json::from_str(&frame.data) {
        Ok(value) => Some(value),
        Err(_) if frame.residual => None,
        Err(e) => {
            out.push(CanonicalStreamEvent::Error(format!(
                "Failed to parse upstream SSE {what}: {e}"
            )));
            None
        }
    }
}

// ---------------------------------------------------------------------------
// OpenAI Chat Completions
// ---------------------------------------------------------------------------

/// Chat Completions SSE decoder.
#[derive(Default)]
pub(crate) struct ChatStreamDecoder;

impl StreamDecoder for ChatStreamDecoder {
    fn decode(&mut self, frame: &SseFrame, out: &mut Vec<CanonicalStreamEvent>) {
        match frame.data.trim() {
            "[DONE]" => return out.push(CanonicalStreamEvent::Done),
            "" => return,
            _ => {}
        }
        let Some(chunk) = parse_payload(frame, "chunk", out) else {
            return;
        };

        // `event: error` marks the error by name; the data may be the bare
        // error object. It fails even after a complete choice (C18).
        if frame.event.eq_ignore_ascii_case("error") {
            let message = chunk
                .get("error")
                .and_then(error_event_message)
                .or_else(|| error_event_message(&chunk))
                .unwrap_or_else(|| "upstream error event in SSE stream".to_string());
            return out.push(CanonicalStreamEvent::Error(message));
        }
        // In-band `{"error": …}` chunks fail only with a reportable message;
        // placeholder shapes some gateways attach to every chunk do not (C12).
        if let Some(message) = chunk
            .get("error")
            .filter(|e| !e.is_null())
            .and_then(error_event_message)
        {
            return out.push(CanonicalStreamEvent::Error(message));
        }

        // Azure content-filter preambles carry ""/0 placeholders that must
        // not freeze the envelope (C14).
        let field = |key: &str| {
            chunk
                .get(key)
                .filter(|v| envelope_value_meaningful(v))
                .cloned()
        };
        let (id, created, model) = (field("id"), field("created"), field("model"));
        if id.is_some() || created.is_some() || model.is_some() {
            out.push(CanonicalStreamEvent::MessageStart { id, created, model });
        }
        // OpenAI semantics: usage is non-null only on the final chunk.
        if let Some(usage) = chunk.get("usage").filter(|u| !u.is_null()) {
            out.push(CanonicalStreamEvent::Usage(usage.clone()));
        }

        // The proxy only ever requests one choice (n=1): aggregate index 0.
        let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|ch| ch.get("index").and_then(Value::as_u64).unwrap_or(0) == 0)
            })
        else {
            return;
        };

        // Normal increments use `delta`; fake-stream relays wrap a complete
        // completion as `message` (sometimes next to an empty `delta: {}`),
        // whose snapshot replaces the accumulated increments (C3).
        let delta_nonempty = choice
            .get("delta")
            .and_then(Value::as_object)
            .is_some_and(|o| !o.is_empty());
        let payload = if delta_nonempty {
            choice.get("delta").map(|d| (d, false))
        } else if let Some(message) = choice.get("message") {
            Some((message, true))
        } else {
            choice.get("delta").map(|d| (d, false))
        };
        out.push(CanonicalStreamEvent::BlockStart {
            snapshot: payload.is_some_and(|(_, snapshot)| snapshot),
        });
        if let Some(reason) = choice.get("finish_reason").filter(|v| !v.is_null()) {
            out.push(CanonicalStreamEvent::Stop(reason.clone()));
        }
        if let Some((payload, _)) = payload {
            decode_chat_payload(payload, out);
        }
    }
}

fn decode_chat_payload(payload: &Value, out: &mut Vec<CanonicalStreamEvent>) {
    let mut text = |s: &str| out.push(CanonicalStreamEvent::Delta(Delta::Text(s.to_string())));
    match payload.get("content") {
        Some(Value::String(s)) => text(s),
        Some(Value::Array(parts)) => {
            for part in parts {
                if let Some(s) = str_at(part, "text").or_else(|| str_at(part, "refusal")) {
                    text(s);
                }
            }
        }
        _ => {}
    }
    // Refusals are visible content downstream; dropping them would turn a
    // refusal into an empty "success" (C15).
    if let Some(refusal) = str_at(payload, "refusal") {
        text(refusal);
    }
    if let Some(reasoning) = extract_reasoning_field_text(payload) {
        out.push(CanonicalStreamEvent::Delta(Delta::Reasoning(reasoning)));
    }
    if let Some(deltas) = payload.get("tool_calls").and_then(Value::as_array) {
        for (pos, tc) in deltas.iter().enumerate() {
            let index = tc
                .get("index")
                .and_then(Value::as_u64)
                .map(|i| i as usize)
                .unwrap_or(pos);
            out.push(tool_call_delta(index, tc, tc.get("function")));
        }
    } else if let Some(fc) = payload.get("function_call").filter(|v| !v.is_null()) {
        // Legacy `function_call` is one tool call; dropping it would map
        // finish_reason "function_call" to tool_use with no tool block (C17).
        out.push(tool_call_delta(0, fc, Some(fc)));
    }
}

fn tool_call_delta(index: usize, call: &Value, function: Option<&Value>) -> CanonicalStreamEvent {
    let non_empty = |v: Option<&str>| v.filter(|s| !s.is_empty()).map(str::to_string);
    let function = function.unwrap_or(&Value::Null);
    // Arguments may arrive as an object/array in message snapshots; keep them
    // serialized instead of executing the tool with empty input (C16).
    let arguments = match function.get("arguments") {
        Some(Value::String(args)) => Some(args.clone()),
        Some(v @ (Value::Object(_) | Value::Array(_))) => {
            Some(serde_json::to_string(v).unwrap_or_default())
        }
        _ => None,
    };
    CanonicalStreamEvent::Delta(Delta::ToolCall {
        index,
        id: non_empty(str_at(call, "id")),
        name: non_empty(str_at(function, "name")),
        arguments,
    })
}

/// Reportable message of an SSE error payload; placeholder shapes (empty
/// object/message/string, `false`) yield `None` (C12).
fn error_event_message(error: &Value) -> Option<String> {
    if let Some(msg) = str_at(error, "message") {
        return (!msg.is_empty()).then(|| msg.to_string());
    }
    error.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Whether an envelope value is meaningful: not null, `""` or numeric zero
/// (including `0.0`).
fn envelope_value_meaningful(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    }
}

/// Renders a collected Chat stream as one `chat.completion`, applying the
/// completeness guards: no choice payload at all, or neither a finish reason
/// nor `[DONE]` (mid-stream truncation), is an error.
pub(crate) fn chat_completion_from_collected(c: CollectedStream) -> Result<Value, ProxyError> {
    let fail = |m: &str| Err(ProxyError::TransformError(m.to_string()));
    if !c.saw_block {
        return fail("No chat completion choices in upstream SSE");
    }
    if c.stop.is_null() && !c.saw_done {
        return fail("Upstream SSE stream appears truncated (no finish_reason or [DONE] marker)");
    }

    // Drop all-empty shells (index holes) instead of emitting phantom tool
    // calls; backfill missing id/name like the stream bridge does, since an
    // empty id breaks the tool_use_id ↔ tool_result round trip.
    let tool_calls: Vec<Value> = c
        .tool_calls
        .into_iter()
        .filter(|(_, tc)| !(tc.id.is_empty() && tc.name.is_empty() && tc.arguments.is_empty()))
        .map(|(index, tc)| {
            let id = if tc.id.is_empty() {
                format!("tool_call_{index}")
            } else {
                tc.id
            };
            let name = if tc.name.is_empty() {
                "unknown_tool".to_string()
            } else {
                tc.name
            };
            json!({
                "id": id,
                "type": "function",
                "function": {"name": name, "arguments": tc.arguments}
            })
        })
        .collect();

    let mut message = serde_json::Map::new();
    message.insert("role".to_string(), json!("assistant"));
    message.insert("content".to_string(), json!(c.text));
    if !c.reasoning.is_empty() {
        message.insert("reasoning_content".to_string(), json!(c.reasoning));
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".to_string(), Value::Array(tool_calls));
    }

    // Synthesize an id when upstream sent none: a null/"" id degrades the
    // usage dedup key to a global constant and overwrites rows (C9).
    let id = if envelope_value_meaningful(&c.id) {
        c.id
    } else {
        json!(uuid::Uuid::new_v4().to_string())
    };
    let mut response = json!({
        "id": id,
        "object": "chat.completion",
        "created": c.created,
        "model": c.model,
        "choices": [{
            "index": 0,
            "message": Value::Object(message),
            "finish_reason": c.stop,
        }],
    });
    if !c.usage.is_null() {
        response["usage"] = c.usage;
    }
    Ok(response)
}

// ---------------------------------------------------------------------------
// OpenAI Responses
// ---------------------------------------------------------------------------

/// Responses SSE decoder.
#[derive(Default)]
pub(crate) struct ResponsesStreamDecoder {
    completed: bool,
}

impl StreamDecoder for ResponsesStreamDecoder {
    fn decode(&mut self, frame: &SseFrame, out: &mut Vec<CanonicalStreamEvent>) {
        // Once completed, the residual tail is ignored entirely: a complete
        // `response.failed` left there must not flip a success into a 422 (C8).
        if (frame.residual && self.completed) || frame.data.trim() == "[DONE]" {
            return;
        }
        let Some(data) = parse_payload(frame, "event", out) else {
            return;
        };
        match frame.event.as_str() {
            "response.output_item.done" => {
                if let Some(item) = data.get("item") {
                    out.push(CanonicalStreamEvent::Item(item.clone()));
                }
            }
            "response.completed" => {
                self.completed = true;
                let response = data.get("response").cloned().unwrap_or(data);
                out.push(CanonicalStreamEvent::Completed(response));
            }
            "response.failed" => {
                let message = data
                    .pointer("/response/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("response.failed event received");
                out.push(CanonicalStreamEvent::Error(message.to_string()));
            }
            _ => {}
        }
    }
}

/// Renders a collected Responses stream: the `response.completed` envelope,
/// with `output` replaced by the streamed items when there are any.
pub(crate) fn responses_object_from_collected(c: CollectedStream) -> Result<Value, ProxyError> {
    let mut response = c.completed.ok_or_else(|| {
        ProxyError::TransformError("No response.completed event in upstream SSE".to_string())
    })?;
    if !c.items.is_empty() {
        let Some(obj) = response.as_object_mut() else {
            return Err(ProxyError::TransformError(
                "response.completed payload is not an object".to_string(),
            ));
        };
        obj.insert("output".to_string(), Value::Array(c.items));
    }
    Ok(response)
}

/// Aggregates a Chat Completions SSE body into one `chat.completion` (#2234
/// fallback for upstreams that answer `stream:false` with unlabeled SSE).
pub(crate) fn chat_sse_to_response_value(body: &str) -> Result<Value, ProxyError> {
    StreamCollector::collect(&mut ChatStreamDecoder, body).and_then(chat_completion_from_collected)
}

/// Aggregates an OpenAI Responses SSE body into one Responses object (Codex
/// OAuth `stream:false` upgrade and the #2234 fallback).
pub(crate) fn responses_sse_to_response_value(body: &str) -> Result<Value, ProxyError> {
    StreamCollector::collect(&mut ResponsesStreamDecoder::default(), body)
        .and_then(responses_object_from_collected)
}

//! Shared Anthropic SSE writer (CCS-093).
//!
//! The OpenAI-chat and Gemini converters frame their Anthropic Messages events
//! through [`AnthropicSseWriter`]: it owns the content-block indices and the set of
//! open blocks, synthesizes a missing message id, and closes every open block before
//! the single `message_delta` + `message_stop` written by [`AnthropicSseWriter::finish`].
//! Failures are framed by [`error_event`]. In test builds the Anthropic-producing
//! converters (chat, Gemini, Responses) are wrapped with [`check_anthropic_sse_stream`],
//! so every existing streaming fixture runs through the protocol checker
//! (`AnthropicSseInvariants`): message_start first, blocks closed before the single
//! message_delta, nothing after message_stop or an error.

use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Frame one SSE event: `event: <name>\ndata: <json>\n\n`.
pub(crate) fn encode_event(name: &str, payload: &Value) -> Bytes {
    let mut frame = String::with_capacity(32 + name.len());
    frame.push_str("event: ");
    frame.push_str(name);
    frame.push_str("\ndata: ");
    frame.push_str(&serde_json::to_string(payload).unwrap_or_default());
    frame.push_str("\n\n");
    Bytes::from(frame)
}

fn default_usage() -> Value {
    json!({
        "input_tokens": 0,
        "output_tokens": 0
    })
}

/// Message and content-block state of one Anthropic stream being written.
#[derive(Debug, Default)]
pub(crate) struct AnthropicSseWriter {
    next_index: u32,
    open: BTreeSet<u32>,
    started: bool,
    terminated: bool,
}

impl AnthropicSseWriter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn has_started(&self) -> bool {
        self.started
    }

    /// `message_start`; a missing or blank id is synthesized (and stored in the slot so
    /// later reads agree).
    pub(crate) fn start(
        &mut self,
        message_id: &mut Option<String>,
        model: &str,
        usage: Value,
    ) -> Bytes {
        debug_assert!(!self.started, "message_start written twice");
        self.started = true;
        encode_event(
            "message_start",
            &json!({
                "type": "message_start",
                "message": {
                    "id": super::ensure_message_id(message_id),
                    "type": "message",
                    "role": "assistant",
                    "model": model,
                    "usage": usage
                }
            }),
        )
    }

    /// Reserve the next content-block index without opening it (tool calls whose
    /// id/name arrive late keep their slot).
    pub(crate) fn allocate_index(&mut self) -> u32 {
        let index = self.next_index;
        self.next_index += 1;
        index
    }

    pub(crate) fn is_open(&self, index: u32) -> bool {
        self.open.contains(&index)
    }

    fn start_block(&mut self, index: u32, content_block: Value) -> Bytes {
        self.open.insert(index);
        encode_event(
            "content_block_start",
            &json!({
                "type": "content_block_start",
                "index": index,
                "content_block": content_block
            }),
        )
    }

    /// Open a text block at a reserved index.
    pub(crate) fn start_text(&mut self, index: u32) -> Bytes {
        self.start_block(index, json!({"type": "text", "text": ""}))
    }

    /// Allocate and open a text block.
    pub(crate) fn open_text(&mut self) -> (u32, Bytes) {
        let index = self.allocate_index();
        (index, self.start_text(index))
    }

    /// Allocate and open a thinking block.
    pub(crate) fn open_thinking(&mut self) -> (u32, Bytes) {
        let index = self.allocate_index();
        let event = self.start_block(index, json!({"type": "thinking", "thinking": ""}));
        (index, event)
    }

    /// Open a tool_use block at a reserved index.
    pub(crate) fn start_tool(&mut self, index: u32, id: &str, name: &str) -> Bytes {
        self.start_block(
            index,
            json!({
                "type": "tool_use",
                "id": id,
                "name": name
            }),
        )
    }

    fn delta(index: u32, delta: Value) -> Bytes {
        encode_event(
            "content_block_delta",
            &json!({
                "type": "content_block_delta",
                "index": index,
                "delta": delta
            }),
        )
    }

    pub(crate) fn text_delta(&self, index: u32, text: &str) -> Bytes {
        Self::delta(index, json!({"type": "text_delta", "text": text}))
    }

    pub(crate) fn thinking_delta(&self, index: u32, thinking: &str) -> Bytes {
        Self::delta(
            index,
            json!({"type": "thinking_delta", "thinking": thinking}),
        )
    }

    pub(crate) fn input_json_delta(&self, index: u32, partial_json: &str) -> Bytes {
        Self::delta(
            index,
            json!({"type": "input_json_delta", "partial_json": partial_json}),
        )
    }

    /// `content_block_stop` for `index`, if it is open.
    pub(crate) fn close(&mut self, index: u32) -> Option<Bytes> {
        self.open.remove(&index).then(|| {
            encode_event(
                "content_block_stop",
                &json!({"type": "content_block_stop", "index": index}),
            )
        })
    }

    /// Close every open block, in index order.
    pub(crate) fn close_open_blocks(&mut self) -> Vec<Bytes> {
        let open: Vec<u32> = self.open.iter().copied().collect();
        open.into_iter()
            .filter_map(|index| self.close(index))
            .collect()
    }

    /// Close open blocks, then exactly one `message_delta` and `message_stop`.
    pub(crate) fn finish(&mut self, stop_reason: Option<&str>, usage: Option<Value>) -> Vec<Bytes> {
        self.finish_with_stop_sequence(stop_reason, None, usage)
    }

    /// [`Self::finish`] carrying the matched `stop_sequence` (if any).
    pub(crate) fn finish_with_stop_sequence(
        &mut self,
        stop_reason: Option<&str>,
        stop_sequence: Option<&str>,
        usage: Option<Value>,
    ) -> Vec<Bytes> {
        debug_assert!(!self.terminated, "finish after the stream terminated");
        let mut events = self.close_open_blocks();
        let usage = usage.filter(Value::is_object).unwrap_or_else(default_usage);
        events.push(encode_event(
            "message_delta",
            &json!({
                "type": "message_delta",
                "delta": {
                    "stop_reason": stop_reason,
                    "stop_sequence": stop_sequence
                },
                "usage": usage
            }),
        ));
        events.push(encode_event(
            "message_stop",
            &json!({"type": "message_stop"}),
        ));
        self.terminated = true;
        events
    }
}

/// Re-emit a complete (non-streaming) Anthropic Messages response as an Anthropic
/// SSE event sequence, for stream:true clients whose upstream answered with JSON.
pub(crate) fn anthropic_message_to_sse_events(message: &Value) -> Vec<Bytes> {
    let mut writer = AnthropicSseWriter::new();
    let mut message_id = message
        .get("id")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let model = message.get("model").and_then(Value::as_str).unwrap_or("");
    let usage = message.get("usage").filter(|usage| usage.is_object());
    // Anthropic reports input-side usage on message_start and the cumulative
    // totals on message_delta.
    let start_usage = usage
        .cloned()
        .map(|mut usage| {
            usage["output_tokens"] = json!(0);
            usage
        })
        .unwrap_or_else(default_usage);

    let mut events = vec![writer.start(&mut message_id, model, start_usage)];
    for block in message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                let (index, start) = writer.open_text();
                events.push(start);
                let text = block.get("text").and_then(Value::as_str).unwrap_or("");
                if !text.is_empty() {
                    events.push(writer.text_delta(index, text));
                }
                events.extend(writer.close(index));
            }
            Some("thinking") => {
                let (index, start) = writer.open_thinking();
                events.push(start);
                let thinking = block.get("thinking").and_then(Value::as_str).unwrap_or("");
                if !thinking.is_empty() {
                    events.push(writer.thinking_delta(index, thinking));
                }
                if let Some(signature) = block.get("signature").and_then(Value::as_str) {
                    events.push(AnthropicSseWriter::delta(
                        index,
                        json!({"type": "signature_delta", "signature": signature}),
                    ));
                }
                events.extend(writer.close(index));
            }
            Some("tool_use") => {
                let index = writer.allocate_index();
                let id = block.get("id").and_then(Value::as_str).unwrap_or("");
                let name = block.get("name").and_then(Value::as_str).unwrap_or("");
                events.push(writer.start_tool(index, id, name));
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                events.push(writer.input_json_delta(
                    index,
                    &serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_string()),
                ));
                events.extend(writer.close(index));
            }
            _ => {
                // Other blocks (redacted_thinking, server tool results, ...) are sent
                // whole in content_block_start.
                let index = writer.allocate_index();
                events.push(writer.start_block(index, block.clone()));
                events.extend(writer.close(index));
            }
        }
    }
    events.extend(writer.finish_with_stop_sequence(
        message.get("stop_reason").and_then(Value::as_str),
        message.get("stop_sequence").and_then(Value::as_str),
        usage.cloned(),
    ));
    events
}

/// The Anthropic `error` event frame.
pub(crate) fn error_event(error_type: &str, message: &str) -> Bytes {
    encode_event(
        "error",
        &json!({
            "type": "error",
            "error": {
                "type": error_type,
                "message": message
            }
        }),
    )
}

/// Pure builders of single Anthropic SSE events (CCS-298) for converters that
/// keep their own block state, such as the Responses → Anthropic stream.
/// Payload keys keep the order that converter has always written: serde_json
/// preserves insertion order in this crate, so the order is part of the bytes.
pub(crate) mod build {
    use super::encode_event;
    use bytes::Bytes;
    use serde_json::{json, Value};

    pub(crate) fn message_start(
        id: impl Into<Value>,
        model: impl Into<Value>,
        usage: Value,
    ) -> Bytes {
        encode_event(
            "message_start",
            &json!({
                "type": "message_start",
                "message": {
                    "id": id.into(),
                    "type": "message",
                    "role": "assistant",
                    "model": model.into(),
                    "usage": usage
                }
            }),
        )
    }

    pub(crate) fn block_start(index: u32, content_block: Value) -> Bytes {
        encode_event(
            "content_block_start",
            &json!({
                "type": "content_block_start",
                "index": index,
                "content_block": content_block
            }),
        )
    }

    pub(crate) fn text_block_start(index: u32) -> Bytes {
        block_start(index, json!({"type": "text", "text": ""}))
    }

    pub(crate) fn thinking_block_start(index: u32) -> Bytes {
        block_start(index, json!({"type": "thinking", "thinking": ""}))
    }

    pub(crate) fn tool_use_block_start(index: u32, id: &str, name: &str) -> Bytes {
        block_start(index, json!({"type": "tool_use", "id": id, "name": name}))
    }

    pub(crate) fn redacted_thinking_block_start(index: u32, data: &str) -> Bytes {
        block_start(index, json!({"type": "redacted_thinking", "data": data}))
    }

    fn block_delta(index: u32, delta: Value) -> Bytes {
        encode_event(
            "content_block_delta",
            &json!({
                "type": "content_block_delta",
                "index": index,
                "delta": delta
            }),
        )
    }

    pub(crate) fn text_delta(index: u32, text: &str) -> Bytes {
        block_delta(index, json!({"type": "text_delta", "text": text}))
    }

    pub(crate) fn input_json_delta(index: u32, partial_json: &str) -> Bytes {
        block_delta(
            index,
            json!({"type": "input_json_delta", "partial_json": partial_json}),
        )
    }

    pub(crate) fn thinking_delta(index: u32, thinking: &str) -> Bytes {
        block_delta(
            index,
            json!({"type": "thinking_delta", "thinking": thinking}),
        )
    }

    pub(crate) fn signature_delta(index: u32, signature: &str) -> Bytes {
        block_delta(
            index,
            json!({"type": "signature_delta", "signature": signature}),
        )
    }

    pub(crate) fn block_stop(index: u32) -> Bytes {
        encode_event(
            "content_block_stop",
            &json!({"type": "content_block_stop", "index": index}),
        )
    }

    pub(crate) fn message_delta(stop_reason: impl Into<Value>, usage: Value) -> Bytes {
        encode_event(
            "message_delta",
            &json!({
                "type": "message_delta",
                "delta": {"stop_reason": stop_reason.into(), "stop_sequence": null},
                "usage": usage
            }),
        )
    }

    pub(crate) fn message_stop() -> Bytes {
        encode_event("message_stop", &json!({"type": "message_stop"}))
    }
}

/// Incremental checker of the Anthropic stream protocol invariants:
/// `message_start` first (or a lone `error`), blocks started once and closed once,
/// deltas only on open blocks, every block closed before the single `message_delta`,
/// `message_stop` only after it, and nothing after `message_stop` or `error`.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct AnthropicSseInvariants {
    decoder: crate::proxy::sse::SseDecoder,
    started: bool,
    open: BTreeSet<u32>,
    seen: BTreeSet<u32>,
    saw_message_delta: bool,
    terminated: Option<&'static str>,
}

#[cfg(test)]
impl AnthropicSseInvariants {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Feed converter output; returns the first violation.
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.decoder.push(bytes);
        while let Some(event) = self.decoder.next_event() {
            let Some(data) = event.data() else {
                continue;
            };
            let value: Value = serde_json::from_str(&data)
                .map_err(|e| format!("event data is not JSON ({e}): {data}"))?;
            let name = event.name(&value).to_string();
            self.check(&name, &value)?;
        }
        Ok(())
    }

    fn check(&mut self, name: &str, value: &Value) -> Result<(), String> {
        if let Some(terminal) = self.terminated {
            return Err(format!("`{name}` after {terminal}"));
        }
        if name != "error" && name != "ping" && !self.started && name != "message_start" {
            return Err(format!("`{name}` before message_start"));
        }
        let index = value.get("index").and_then(Value::as_u64).map(|i| i as u32);
        match name {
            "message_start" => {
                if self.started {
                    return Err("second message_start".into());
                }
                let id = value.pointer("/message/id").and_then(Value::as_str);
                if id.is_none_or(|id| id.trim().is_empty()) {
                    return Err("message_start without an id".into());
                }
                self.started = true;
            }
            "content_block_start" => {
                let index = index.ok_or("content_block_start without index")?;
                if self.saw_message_delta {
                    return Err(format!("block {index} started after message_delta"));
                }
                if !self.seen.insert(index) {
                    return Err(format!("block {index} started twice"));
                }
                self.open.insert(index);
            }
            "content_block_delta" => {
                let index = index.ok_or("content_block_delta without index")?;
                if !self.open.contains(&index) {
                    return Err(format!("delta for block {index} that is not open"));
                }
            }
            "content_block_stop" => {
                let index = index.ok_or("content_block_stop without index")?;
                if !self.open.remove(&index) {
                    return Err(format!("stop for block {index} that is not open"));
                }
            }
            "message_delta" => {
                if self.saw_message_delta {
                    return Err("second message_delta".into());
                }
                if !self.open.is_empty() {
                    return Err(format!("message_delta with open blocks {:?}", self.open));
                }
                self.saw_message_delta = true;
            }
            "message_stop" => {
                if !self.saw_message_delta {
                    return Err("message_stop without message_delta".into());
                }
                self.terminated = Some("message_stop");
            }
            "error" => self.terminated = Some("error"),
            _ => {}
        }
        Ok(())
    }

    /// At the end of the stream: it must have terminated, unless nothing was written.
    pub(crate) fn finish(&self) -> Result<(), String> {
        if self.started && self.terminated.is_none() {
            return Err("stream ended without message_stop or error".into());
        }
        Ok(())
    }
}

/// Test-build wrapper: panic on the first protocol violation in a converter's output.
#[cfg(test)]
pub(crate) fn check_anthropic_sse_stream<S>(
    stream: S,
) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send
where
    S: futures::Stream<Item = Result<Bytes, std::io::Error>> + Send,
{
    use futures::StreamExt;
    async_stream::stream! {
        let mut checker = AnthropicSseInvariants::new();
        futures::pin_mut!(stream);
        while let Some(item) = stream.next().await {
            if let Ok(bytes) = &item {
                if let Err(violation) = checker.push(bytes) {
                    panic!("Anthropic SSE invariant violated: {violation}");
                }
            }
            yield item;
        }
        if let Err(violation) = checker.finish() {
            panic!("Anthropic SSE invariant violated: {violation}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(events: &[Bytes]) -> String {
        events
            .iter()
            .map(|b| String::from_utf8_lossy(b).to_string())
            .collect()
    }

    fn check(sse: &str) -> Result<(), String> {
        let mut checker = AnthropicSseInvariants::new();
        checker.push(sse.as_bytes())?;
        checker.finish()
    }

    #[test]
    fn message_reemitted_as_sse_satisfies_invariants_and_round_trips() {
        let message = json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "gpt-test",
            "content": [
                {"type": "thinking", "thinking": "hmm", "signature": "sig"},
                {"type": "text", "text": "hello"},
                {"type": "tool_use", "id": "toolu_1", "name": "shell", "input": {"cmd": "ls"}}
            ],
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 7, "output_tokens": 3}
        });
        let sse = text(&anthropic_message_to_sse_events(&message));
        check(&sse).unwrap();

        // The Anthropic stream converter reads every block back.
        let response =
            crate::proxy::providers::streaming_codex_anthropic::anthropic_sse_body_to_responses(
                &sse,
                Default::default(),
                Default::default(),
            )
            .unwrap();
        assert_eq!(response["id"], "resp_msg_1");
        assert_eq!(response["status"], "completed");
        let output = response["output"].as_array().unwrap();
        assert_eq!(output[0]["type"], "reasoning");
        assert_eq!(output[0]["summary"][0]["text"], "hmm");
        assert_eq!(output[1]["content"][0]["text"], "hello");
        assert_eq!(output[2]["type"], "function_call");
        let arguments: serde_json::Value =
            serde_json::from_str(output[2]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(arguments, json!({"cmd": "ls"}));
        assert_eq!(response["usage"]["input_tokens"], 7);
        assert_eq!(response["usage"]["output_tokens"], 3);
    }

    #[test]
    fn writer_output_satisfies_the_invariants() {
        let mut writer = AnthropicSseWriter::new();
        let mut id = None;
        let mut events = vec![writer.start(&mut id, "m", default_usage())];
        let (text_index, start) = writer.open_text();
        events.push(start);
        events.push(writer.text_delta(text_index, "hi"));
        let tool = writer.allocate_index();
        events.push(writer.start_tool(tool, "call_1", "f"));
        events.push(writer.input_json_delta(tool, "{}"));
        events.extend(writer.finish(Some("tool_use"), None));

        assert!(id.as_deref().is_some_and(|id| !id.is_empty()));
        let sse = text(&events);
        check(&sse).unwrap();
        // Both blocks were closed (in index order) before the message_delta.
        let stops: Vec<_> = sse
            .match_indices("content_block_stop")
            .map(|(i, _)| i)
            .collect();
        let delta = sse.find("event: message_delta").unwrap();
        assert_eq!(stops.len(), 4, "event name + type per stop");
        assert!(stops.iter().all(|stop| *stop < delta));
    }

    #[test]
    fn encode_event_frames_name_and_json() {
        let frame = encode_event("ping", &json!({"type": "ping"}));
        assert_eq!(&frame[..], b"event: ping\ndata: {\"type\":\"ping\"}\n\n");
    }

    #[test]
    fn checker_rejects_protocol_violations() {
        let start = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\"}}\n\n";
        let open =
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0}\n\n";
        let close =
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n";
        let delta = "event: message_delta\ndata: {\"type\":\"message_delta\"}\n\n";
        let stop = "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        let error = "event: error\ndata: {\"type\":\"error\"}\n\n";

        assert!(check(&format!("{start}{open}{close}{delta}{stop}")).is_ok());
        assert!(check(error).is_ok(), "a lone error is a valid stream");
        assert!(check(&format!("{start}{error}")).is_ok());

        assert!(check(open).is_err(), "message_start must come first");
        assert!(
            check(&format!("{start}{open}{delta}{stop}")).is_err(),
            "open block at message_delta"
        );
        assert!(
            check(&format!("{start}{delta}{delta}{stop}")).is_err(),
            "two message_delta"
        );
        assert!(
            check(&format!("{start}{error}{delta}")).is_err(),
            "nothing after error"
        );
        assert!(
            check(&format!("{start}{delta}{stop}{error}")).is_err(),
            "nothing after message_stop"
        );
        assert!(
            check(&format!("{start}{open}{close}{close}")).is_err(),
            "double close"
        );
        assert!(check(start).is_err(), "unterminated stream");
        assert!(
            check("event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"\"}}\n\n").is_err(),
            "empty message id"
        );
    }

    #[test]
    fn reemitted_message_carries_stop_sequence() {
        let events = anthropic_message_to_sse_events(&json!({
            "id": "msg_1",
            "model": "m",
            "content": [{"type": "text", "text": "a"}],
            "stop_reason": "stop_sequence",
            "stop_sequence": "END",
            "usage": {"input_tokens": 1, "output_tokens": 1}
        }));
        let sse = String::from_utf8(events.concat()).unwrap();
        assert!(sse.contains(r#""stop_sequence":"END""#), "{sse}");
    }
}

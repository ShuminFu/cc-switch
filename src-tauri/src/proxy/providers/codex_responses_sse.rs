//! Builders for the OpenAI Responses SSE envelope the Codex client understands
//! (used by the Responses encoder, `canonical/openai_responses.rs`).
//!
//! Every event is `event: <name>` plus `data: {"type": <name>, …}`. Item events share
//! one layout — `item_id`, `output_index`, an optional part index (`content_index` /
//! `summary_index`, always 0) and one payload field — so they are built by
//! [`item_event`] from that description instead of one hand-written object each.

use bytes::Bytes;
use serde_json::{json, Value};

/// Serialize one Responses SSE event with the standard `event:`/`data:` framing.
pub(crate) fn sse_event(event: &str, data: Value) -> Bytes {
    Bytes::from(format!(
        "event: {event}\ndata: {}\n\n",
        serde_json::to_string(&data).unwrap_or_default()
    ))
}

/// `{"type": name, …fields}` as an SSE event named `name`
fn typed_event(name: &str, fields: Value) -> Bytes {
    let mut data = json!({ "type": name });
    if let (Some(data), Value::Object(fields)) = (data.as_object_mut(), fields) {
        data.extend(fields);
    }
    sse_event(name, data)
}

/// Which part index an item event carries
#[derive(Clone, Copy)]
enum Part {
    None,
    Content,
    Summary,
}

/// An item-level event: `item_id`, `output_index`, the part index, then `key: value`
fn item_event(
    name: &str,
    output_index: u32,
    item_id: &str,
    part: Part,
    key: &str,
    value: Value,
) -> Bytes {
    let mut fields = json!({ "item_id": item_id, "output_index": output_index });
    match part {
        Part::None => {}
        Part::Content => fields["content_index"] = json!(0),
        Part::Summary => fields["summary_index"] = json!(0),
    }
    fields[key] = value;
    typed_event(name, fields)
}

fn output_text_part(text: &str) -> Value {
    json!({ "type": "output_text", "text": text, "annotations": [] })
}

fn summary_part(text: &str) -> Value {
    json!({ "type": "summary_text", "text": text })
}

// Response lifecycle: the caller builds the whole `response` object.

pub(crate) fn response_created(response: &Value) -> Bytes {
    typed_event("response.created", json!({ "response": response }))
}

pub(crate) fn response_in_progress(response: &Value) -> Bytes {
    typed_event("response.in_progress", json!({ "response": response }))
}

pub(crate) fn response_completed(response: &Value) -> Bytes {
    typed_event("response.completed", json!({ "response": response }))
}

pub(crate) fn response_failed(response: &Value) -> Bytes {
    typed_event("response.failed", json!({ "response": response }))
}

/// `response.output_item.added` with a caller-built item.
pub(crate) fn output_item_added(output_index: u32, item: &Value) -> Bytes {
    typed_event(
        "response.output_item.added",
        json!({ "output_index": output_index, "item": item }),
    )
}

/// `response.output_item.done` with a caller-built item.
pub(crate) fn output_item_done(output_index: u32, item: &Value) -> Bytes {
    typed_event(
        "response.output_item.done",
        json!({ "output_index": output_index, "item": item }),
    )
}

// Assistant message (text) lifecycle

/// `response.output_item.added` for an in-progress assistant message.
pub(crate) fn message_item_added(output_index: u32, item_id: &str) -> Bytes {
    output_item_added(
        output_index,
        &json!({
            "id": item_id,
            "type": "message",
            "status": "in_progress",
            "role": "assistant",
            "content": []
        }),
    )
}

/// `response.content_part.added` for the (empty) output_text part of a message.
pub(crate) fn message_content_part_added(output_index: u32, item_id: &str) -> Bytes {
    let part = output_text_part("");
    item_event(
        "response.content_part.added",
        output_index,
        item_id,
        Part::Content,
        "part",
        part,
    )
}

pub(crate) fn output_text_delta(output_index: u32, item_id: &str, delta: &str) -> Bytes {
    let name = "response.output_text.delta";
    item_event(
        name,
        output_index,
        item_id,
        Part::Content,
        "delta",
        json!(delta),
    )
}

/// The completed assistant-message item value.
pub(crate) fn message_item(item_id: &str, text: &str) -> Value {
    json!({
        "id": item_id,
        "type": "message",
        "status": "completed",
        "role": "assistant",
        "content": [output_text_part(text)]
    })
}

/// Close an assistant message: emits `output_text.done` → `content_part.done` →
/// `output_item.done`, and returns the completed item so the caller can record it.
pub(crate) fn message_close(output_index: u32, item_id: &str, text: &str) -> (Vec<Bytes>, Value) {
    let item = message_item(item_id, text);
    let events = vec![
        item_event(
            "response.output_text.done",
            output_index,
            item_id,
            Part::Content,
            "text",
            json!(text),
        ),
        item_event(
            "response.content_part.done",
            output_index,
            item_id,
            Part::Content,
            "part",
            output_text_part(text),
        ),
        output_item_done(output_index, &item),
    ];
    (events, item)
}

// Reasoning (summary) lifecycle

/// `response.output_item.added` for an in-progress reasoning item.
pub(crate) fn reasoning_item_added(output_index: u32, item_id: &str) -> Bytes {
    output_item_added(
        output_index,
        &json!({ "id": item_id, "type": "reasoning", "status": "in_progress", "summary": [] }),
    )
}

/// `response.reasoning_summary_part.added` for the (empty) summary part.
pub(crate) fn reasoning_summary_part_added(output_index: u32, item_id: &str) -> Bytes {
    let name = "response.reasoning_summary_part.added";
    item_event(
        name,
        output_index,
        item_id,
        Part::Summary,
        "part",
        summary_part(""),
    )
}

pub(crate) fn reasoning_summary_text_delta(output_index: u32, item_id: &str, delta: &str) -> Bytes {
    let name = "response.reasoning_summary_text.delta";
    item_event(
        name,
        output_index,
        item_id,
        Part::Summary,
        "delta",
        json!(delta),
    )
}

/// The completed reasoning item value (no `status` field).
pub(crate) fn reasoning_item(item_id: &str, text: &str) -> Value {
    json!({ "id": item_id, "type": "reasoning", "summary": [summary_part(text)] })
}

/// Close a reasoning item: emits `reasoning_summary_text.done` →
/// `reasoning_summary_part.done` → `output_item.done`, and returns the completed item.
pub(crate) fn reasoning_close(output_index: u32, item_id: &str, text: &str) -> (Vec<Bytes>, Value) {
    let item = reasoning_item(item_id, text);
    let events = reasoning_close_with_item(output_index, item_id, text, &item, true);
    (events, item)
}

/// Close a reasoning item whose completed shape is supplied by the caller (Anthropic
/// attaches opaque signed / redacted thinking in `encrypted_content`).
pub(crate) fn reasoning_close_with_item(
    output_index: u32,
    item_id: &str,
    text: &str,
    item: &Value,
    has_visible_summary: bool,
) -> Vec<Bytes> {
    let mut events = Vec::new();
    if has_visible_summary {
        events.extend([
            item_event(
                "response.reasoning_summary_text.done",
                output_index,
                item_id,
                Part::Summary,
                "text",
                json!(text),
            ),
            item_event(
                "response.reasoning_summary_part.done",
                output_index,
                item_id,
                Part::Summary,
                "part",
                summary_part(text),
            ),
        ]);
    }
    events.push(output_item_done(output_index, item));
    events
}

// Tool-call argument streaming

pub(crate) fn function_call_arguments_delta(
    output_index: u32,
    item_id: &str,
    delta: &str,
) -> Bytes {
    let name = "response.function_call_arguments.delta";
    item_event(
        name,
        output_index,
        item_id,
        Part::None,
        "delta",
        json!(delta),
    )
}

pub(crate) fn function_call_arguments_done(
    output_index: u32,
    item_id: &str,
    arguments: &str,
) -> Bytes {
    let name = "response.function_call_arguments.done";
    item_event(
        name,
        output_index,
        item_id,
        Part::None,
        "arguments",
        json!(arguments),
    )
}

/// `response.custom_tool_call_input.delta` (freeform tools only).
pub(crate) fn custom_tool_call_input_delta(output_index: u32, item_id: &str, delta: &str) -> Bytes {
    let name = "response.custom_tool_call_input.delta";
    item_event(
        name,
        output_index,
        item_id,
        Part::None,
        "delta",
        json!(delta),
    )
}

/// `response.custom_tool_call_input.done` (freeform tools only).
pub(crate) fn custom_tool_call_input_done(output_index: u32, item_id: &str, input: &str) -> Bytes {
    let name = "response.custom_tool_call_input.done";
    item_event(
        name,
        output_index,
        item_id,
        Part::None,
        "input",
        json!(input),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(bytes: &Bytes) -> String {
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[test]
    fn sse_event_framing() {
        let ev = sse_event("response.created", json!({ "a": 1 }));
        assert_eq!(body(&ev), "event: response.created\ndata: {\"a\":1}\n\n");
    }

    #[test]
    fn message_close_shapes_match_legacy() {
        let (events, item) = message_close(2, "resp_1_msg", "hi");
        assert_eq!(events.len(), 3);
        assert!(body(&events[0]).contains("\"type\":\"response.output_text.done\""));
        assert!(body(&events[0]).contains("\"text\":\"hi\""));
        assert!(body(&events[1]).contains("\"type\":\"response.content_part.done\""));
        assert!(body(&events[2]).contains("\"type\":\"response.output_item.done\""));
        assert_eq!(item["type"], "message");
        assert_eq!(item["status"], "completed");
        assert_eq!(item["content"][0]["text"], "hi");
    }

    #[test]
    fn reasoning_close_item_has_no_status() {
        let (events, item) = reasoning_close(0, "rs_1", "because");
        assert_eq!(events.len(), 3);
        assert!(body(&events[0]).contains("\"type\":\"response.reasoning_summary_text.done\""));
        assert!(body(&events[1]).contains("\"type\":\"response.reasoning_summary_part.done\""));
        // The completed reasoning item intentionally carries no `status` field.
        assert!(item.get("status").is_none());
        assert_eq!(item["summary"][0]["text"], "because");
    }

    #[test]
    fn message_item_added_is_in_progress() {
        let ev = message_item_added(0, "m1");
        let s = body(&ev);
        assert!(s.contains("\"type\":\"response.output_item.added\""));
        assert!(s.contains("\"status\":\"in_progress\""));
        assert!(s.contains("\"role\":\"assistant\""));
    }

    #[test]
    fn function_call_argument_events() {
        assert!(body(&function_call_arguments_delta(1, "fc_x", "{\"a\":"))
            .contains("\"type\":\"response.function_call_arguments.delta\""));
        assert!(body(&function_call_arguments_done(1, "fc_x", "{\"a\":1}"))
            .contains("\"arguments\":\"{\\\"a\\\":1}\""));
    }
}

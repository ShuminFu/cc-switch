//! Golden bytes of the Responses → Anthropic stream conversion (CCS-298
//! follow-up): the exact Anthropic SSE each upstream path produces, so a
//! refactor of `streaming_responses` that changes any byte fails here.
//!
//! The converter produced these bytes both before the CCS-298 split and after
//! it. Every upstream response carries an id, so no message id is random.

use super::streaming_responses::create_anthropic_sse_stream_from_responses;
use bytes::Bytes;
use futures::{stream, StreamExt};
use serde_json::{json, Value};

/// Render Responses events (`{"type": ...}` objects) as an SSE body.
fn responses_sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect()
}

/// The Anthropic SSE the converter yields for `chunks`, frames concatenated.
async fn convert(chunks: Vec<Result<Bytes, std::io::Error>>) -> String {
    create_anthropic_sse_stream_from_responses(stream::iter(chunks))
        .map(|frame| String::from_utf8(frame.expect("frame").to_vec()).expect("UTF-8 frame"))
        .collect()
        .await
}

/// Check the conversion of `body` against `golden`, sent whole and in 5-byte
/// chunks: how the network splits the body must not change a byte.
async fn assert_golden(body: &str, golden: &str) {
    let whole = convert(vec![Ok(Bytes::from(body.to_string()))]).await;
    assert_eq!(whole, golden, "whole body");
    let chunks = body
        .as_bytes()
        .chunks(5)
        .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
        .collect();
    assert_eq!(convert(chunks).await, golden, "5-byte chunks");
}

fn created(id: &str) -> Value {
    json!({"type": "response.created", "response": {"id": id, "model": "gpt-5", "status": "in_progress"}})
}

/// A message item `msg_id` at `output_index`, streamed as `deltas`.
fn streamed_message(msg_id: &str, output_index: u32, deltas: &[&str]) -> Vec<Value> {
    let text: String = deltas.concat();
    let mut events = vec![
        json!({"type": "response.output_item.added", "output_index": output_index,
            "item": {"type": "message", "id": msg_id, "role": "assistant", "content": []}}),
        json!({"type": "response.content_part.added", "item_id": msg_id,
            "output_index": output_index, "content_index": 0,
            "part": {"type": "output_text", "text": ""}}),
    ];
    events.extend(deltas.iter().map(|delta| {
        json!({"type": "response.output_text.delta", "item_id": msg_id,
            "output_index": output_index, "content_index": 0, "delta": delta})
    }));
    events.extend([
        json!({"type": "response.output_text.done", "item_id": msg_id,
            "output_index": output_index, "content_index": 0, "text": text}),
        json!({"type": "response.content_part.done", "item_id": msg_id,
            "output_index": output_index, "content_index": 0,
            "part": {"type": "output_text", "text": text}}),
        json!({"type": "response.output_item.done", "output_index": output_index,
            "item": {"type": "message", "id": msg_id, "role": "assistant",
                "content": [{"type": "output_text", "text": text}]}}),
    ]);
    events
}

fn completed(id: &str, usage: Value) -> Value {
    json!({"type": "response.completed",
        "response": {"id": id, "model": "gpt-5", "status": "completed", "usage": usage}})
}

const TEXT: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_text","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":", world"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":8,"output_tokens":3,"cache_read_input_tokens":4}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[tokio::test]
async fn golden_text_turn() {
    let mut events = vec![created("resp_text")];
    events.extend(streamed_message("msg_text", 0, &["Hello", ", world"]));
    events.push(completed(
        "resp_text",
        json!({"input_tokens": 12, "output_tokens": 3,
            "input_tokens_details": {"cached_tokens": 4}}),
    ));
    assert_golden(&responses_sse(&events), TEXT).await;
}

const THINKING: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_think","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Weighing "}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"options."}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"ccswitch-openai-reasoning-v1:eyJ0eXBlIjoicmVhc29uaW5nIiwiaWQiOiJyc190aGluayIsInN1bW1hcnkiOlt7InR5cGUiOiJzdW1tYXJ5X3RleHQiLCJ0ZXh0IjoiV2VpZ2hpbmcgb3B0aW9ucy4ifV0sImVuY3J5cHRlZF9jb250ZW50IjoiZ0FBQUF0aGluayJ9"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Pick B."}}

event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":20,"output_tokens":9}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[tokio::test]
async fn golden_thinking_with_a_signature() {
    let summary = json!([{"type": "summary_text", "text": "Weighing options."}]);
    let mut events = vec![
        created("resp_think"),
        json!({"type": "response.output_item.added", "output_index": 0,
            "item": {"type": "reasoning", "id": "rs_think", "summary": []}}),
        json!({"type": "response.reasoning_summary_part.added", "item_id": "rs_think",
            "output_index": 0, "summary_index": 0, "part": {"type": "summary_text", "text": ""}}),
        json!({"type": "response.reasoning_summary_text.delta", "item_id": "rs_think",
            "output_index": 0, "summary_index": 0, "delta": "Weighing "}),
        json!({"type": "response.reasoning_summary_text.delta", "item_id": "rs_think",
            "output_index": 0, "summary_index": 0, "delta": "options."}),
        json!({"type": "response.reasoning_summary_text.done", "item_id": "rs_think",
            "output_index": 0, "summary_index": 0, "text": "Weighing options."}),
        json!({"type": "response.output_item.done", "output_index": 0,
            "item": {"type": "reasoning", "id": "rs_think", "summary": summary,
                "encrypted_content": "gAAAAthink"}}),
    ];
    events.extend(streamed_message("msg_think", 1, &["Pick B."]));
    events.push(completed(
        "resp_think",
        json!({"input_tokens": 20, "output_tokens": 9,
            "output_tokens_details": {"reasoning_tokens": 5}}),
    ));
    assert_golden(&responses_sse(&events), THINKING).await;
}

const TOOL_USE: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_tool","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"call_1","name":"get_weather"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"city\":"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"\"Paris\"}"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"input_tokens":30,"output_tokens":7}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[tokio::test]
async fn golden_tool_use() {
    let item = json!({"type": "function_call", "id": "fc_1", "call_id": "call_1",
        "name": "get_weather", "arguments": ""});
    let mut done_item = item.clone();
    done_item["arguments"] = json!("{\"city\":\"Paris\"}");
    done_item["status"] = json!("completed");
    let events = [
        created("resp_tool"),
        json!({"type": "response.output_item.added", "output_index": 0, "item": item}),
        json!({"type": "response.function_call_arguments.delta", "item_id": "fc_1",
            "output_index": 0, "delta": "{\"city\":"}),
        json!({"type": "response.function_call_arguments.delta", "item_id": "fc_1",
            "output_index": 0, "delta": "\"Paris\"}"}),
        json!({"type": "response.function_call_arguments.done", "item_id": "fc_1",
            "output_index": 0, "arguments": "{\"city\":\"Paris\"}"}),
        json!({"type": "response.output_item.done", "output_index": 0, "item": done_item}),
        completed("resp_tool", json!({"input_tokens": 30, "output_tokens": 7})),
    ];
    assert_golden(&responses_sse(&events), TOOL_USE).await;
}

const REDACTED_THINKING: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_redacted","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking","data":"ccswitch-openai-reasoning-v1:eyJ0eXBlIjoicmVhc29uaW5nIiwiaWQiOiJyc19yZWRhY3RlZCIsInN1bW1hcnkiOltdLCJlbmNyeXB0ZWRfY29udGVudCI6ImdBQUFBc2VjcmV0In0"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Done."}}

event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":8,"output_tokens":2}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[tokio::test]
async fn golden_redacted_thinking() {
    let mut events = vec![
        created("resp_redacted"),
        json!({"type": "response.output_item.added", "output_index": 0,
            "item": {"type": "reasoning", "id": "rs_redacted", "summary": []}}),
        json!({"type": "response.output_item.done", "output_index": 0,
            "item": {"type": "reasoning", "id": "rs_redacted", "summary": [],
                "encrypted_content": "gAAAAsecret"}}),
    ];
    events.extend(streamed_message("msg_redacted", 1, &["Done."]));
    events.push(completed(
        "resp_redacted",
        json!({"input_tokens": 8, "output_tokens": 2}),
    ));
    assert_golden(&responses_sse(&events), REDACTED_THINKING).await;
}

const ERROR: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_error","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Part"}}

event: error
data: {"type":"error","error":{"type":"server_error","message":"The server had an error"}}

"#;

#[tokio::test]
async fn golden_failed_response() {
    let mut events = vec![created("resp_error")];
    events.extend(
        streamed_message("msg_error", 0, &["Part"])
            .into_iter()
            .take(3),
    );
    events.push(
        json!({"type": "response.failed", "response": {"id": "resp_error",
        "status": "failed",
        "error": {"code": "server_error", "message": "The server had an error"}}}),
    );
    assert_golden(&responses_sse(&events), ERROR).await;
}

const EOF: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_eof","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Cut sho"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"max_tokens","stop_sequence":null},"usage":{"input_tokens":0,"output_tokens":0}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[tokio::test]
async fn golden_eof_before_a_terminal_event() {
    let mut events = vec![created("resp_eof")];
    events.extend(
        streamed_message("msg_eof", 0, &["Cut sho"])
            .into_iter()
            .take(3),
    );
    assert_golden(&responses_sse(&events), EOF).await;
}

const TRANSPORT_ERROR: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_transport","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":0,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hal"}}

event: error
data: {"type":"error","error":{"type":"stream_error","message":"Stream error: connection reset by peer"}}

"#;

#[tokio::test]
async fn golden_transport_error() {
    let mut events = vec![created("resp_transport")];
    events.extend(
        streamed_message("msg_transport", 0, &["Hal"])
            .into_iter()
            .take(3),
    );
    let output = convert(vec![
        Ok(Bytes::from(responses_sse(&events))),
        Err(std::io::Error::other("connection reset by peer")),
    ])
    .await;
    assert_eq!(output, TRANSPORT_ERROR);
}

const JSON_DOCUMENT: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"resp_json","type":"message","role":"assistant","model":"gpt-5","usage":{"input_tokens":5,"output_tokens":0}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Whole body."}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":5,"output_tokens":2}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[tokio::test]
async fn golden_json_document() {
    // A gateway that ignored stream:true; the blank line must not split it.
    let body = r#"{
  "id": "resp_json",

  "object": "response",
  "model": "gpt-5",
  "status": "completed",
  "output": [{"type": "message", "id": "msg_json", "role": "assistant",
    "content": [{"type": "output_text", "text": "Whole body."}]}],
  "usage": {"input_tokens": 5, "output_tokens": 2}
}
"#;
    assert_golden(body, JSON_DOCUMENT).await;
}

//! REF-20: the SSE → IR aggregators (streaming decoders + `StreamFold`).

use super::*;
use crate::proxy::providers::bridge::anthropic::encode_response;
use crate::proxy::providers::transform_codex_anthropic::anthropic_response_to_responses;

/// The Anthropic message an aggregated Anthropic SSE body encodes to.
fn anthropic_message(sse: &str) -> Result<Value, ProxyError> {
    anthropic_sse_to_ir(sse).map(|response| encode_response(&response))
}

/// The Anthropic message an aggregated Responses SSE body encodes to.
fn responses_message(sse: &str) -> Result<Value, ProxyError> {
    responses_sse_to_ir(sse).map(|response| encode_response(&response))
}

// ==================== Anthropic SSE ====================

#[test]
fn test_anthropic_sse_aggregation_text_and_usage() {
    let sse = "event: message_start\n\
data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude\",\"content\":[],\"stop_reason\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":0}}}\n\n\
event: content_block_start\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\" world\"}}\n\n\
event: content_block_stop\n\
data: {\"type\":\"content_block_stop\",\"index\":0}\n\n\
event: message_delta\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":7}}\n\n\
event: message_stop\n\
data: {\"type\":\"message_stop\"}\n\n";
    let msg = anthropic_message(sse).unwrap();
    assert_eq!(msg["content"][0]["type"], "text");
    assert_eq!(msg["content"][0]["text"], "Hello world");
    assert_eq!(msg["stop_reason"], "end_turn");
    assert_eq!(msg["usage"]["input_tokens"], 10);
    assert_eq!(msg["usage"]["output_tokens"], 7);

    // The aggregated result can be converted directly into Responses.
    let resp = anthropic_response_to_responses(msg).unwrap();
    assert_eq!(resp["status"], "completed");
    assert_eq!(resp["output"][0]["content"][0]["text"], "Hello world");
}

#[test]
fn test_anthropic_sse_aggregation_tool_use_partial_json() {
    let sse = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"c\",\"content\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_1\",\"name\":\"get_weather\",\"input\":{}}}\n\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"city\\\":\"}}\n\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"Tokyo\\\"}\"}}\n\n\
data: {\"type\":\"content_block_stop\",\"index\":0}\n\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":3}}\n\n";
    let msg = anthropic_message(sse).unwrap();
    assert_eq!(msg["content"][0]["type"], "tool_use");
    assert_eq!(msg["content"][0]["name"], "get_weather");
    assert_eq!(msg["content"][0]["input"]["city"], "Tokyo");
    assert_eq!(msg["stop_reason"], "tool_use");
}

#[test]
fn test_anthropic_sse_aggregation_tool_use_input_only_in_start() {
    // Parity guard with the live streaming emitter's
    // `test_tool_use_input_only_in_start_event`: a gateway that carries the full tool
    // `input` on content_block_start and emits NO input_json_delta must still resolve
    // the same arguments (the empty-accum fallback keeps the start-carried input).
    let sse = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"c\",\"content\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_1\",\"name\":\"get_weather\",\"input\":{\"city\":\"Tokyo\"}}}\n\n\
data: {\"type\":\"content_block_stop\",\"index\":0}\n\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":3}}\n\n";
    let msg = anthropic_message(sse).unwrap();
    assert_eq!(msg["content"][0]["type"], "tool_use");
    assert_eq!(msg["content"][0]["name"], "get_weather");
    // Identical to the deltas-only case above — neither path may drop start input.
    assert_eq!(msg["content"][0]["input"]["city"], "Tokyo");
    assert_eq!(msg["stop_reason"], "tool_use");
}

#[test]
fn test_anthropic_sse_aggregation_missing_message_start_errors() {
    let sse = "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n";
    assert!(anthropic_message(sse).is_err());
}

#[test]
fn test_anthropic_sse_aggregation_error_event_errors() {
    let sse = "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"overloaded\"}}\n\n";
    assert!(anthropic_message(sse).is_err());
}

#[test]
fn test_anthropic_sse_aggregation_tolerates_missing_trailing_blank_line() {
    // The last event missing a trailing blank line (truncated stream) should still be processed.
    let sse = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"c\",\"content\":[],\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"hi\"}}\n\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}";
    let msg = anthropic_message(sse).unwrap();
    assert_eq!(msg["stop_reason"], "end_turn");
    assert_eq!(msg["usage"]["output_tokens"], 2);
}

#[test]
fn test_anthropic_sse_aggregation_truncated_output_is_incomplete() {
    let sse = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"content\":[]}}\n\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"partial\"}}\n\n";
    let message = anthropic_message(sse).unwrap();
    let response = anthropic_response_to_responses(message).unwrap();
    assert_eq!(response["status"], "incomplete");
    assert_eq!(
        response["incomplete_details"]["reason"],
        "max_output_tokens"
    );
}

#[test]
fn test_anthropic_sse_aggregation_truncated_without_output_errors() {
    let sse = "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"content\":[]}}\n\n";
    assert!(anthropic_message(sse).is_err());
}

// ==================== Responses SSE ====================

#[test]
fn responses_sse_handles_missing_trailing_blank_line() {
    // 错标 SSE 兜底/非规范上游：最后的 response.completed 后没有空行分隔
    let sse = "event: response.completed\n\
data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_tail\",\"status\":\"completed\",\"model\":\"gpt-5.4\",\"output\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":1}}}\n";

    let response = responses_message(sse).unwrap();

    assert_eq!(response["id"], "resp_tail");
}

#[test]
fn responses_sse_ignores_truncated_trailing_block() {
    // 截断的残余尾块不能破坏已聚合好的完整响应（codex_oauth 路径复用本函数）
    let sse = "event: response.completed\n\
data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_ok\",\"status\":\"completed\",\"model\":\"gpt-5.4\",\"output\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":1}}}\n\
\n\
event: response.extra\n\
data: {\"type\":\"resp";

    let response = responses_message(sse).unwrap();

    assert_eq!(response["id"], "resp_ok");
}

#[test]
fn responses_sse_completed_then_trailing_failed_keeps_success() {
    // C8：已拿到 response.completed 后，残余里的完整 response.failed 不得翻车
    // （codex_oauth 聚合路径复用本函数，此前该尾块被忽略=成功）
    let sse = "event: response.completed\n\
data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_ok\",\"status\":\"completed\",\"model\":\"gpt-5.4\",\"output\":[]}}\n\n\
event: response.failed\n\
data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"boom\"}}}\n";

    let response = responses_message(sse).unwrap();
    assert_eq!(response["id"], "resp_ok");
}

#[test]
fn responses_sse_collects_output_items() {
    // The aggregator follows the stream's deltas, as the streaming path does.
    let sse = r#"event: response.output_item.added
data: {"type":"response.output_item.added","output_index":0,"item":{"id":"msg_1","type":"message","role":"assistant","content":[]}}

event: response.output_text.delta
data: {"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"hello"}

event: response.output_item.done
data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"output_text","text":"hello"}]}}

event: response.completed
data: {"type":"response.completed","response":{"id":"resp_1","status":"completed","model":"gpt-5.4","output":[],"usage":{"input_tokens":10,"output_tokens":2}}}

"#;

    let response = responses_message(sse).unwrap();

    assert_eq!(response["id"], "resp_1");
    assert_eq!(response["content"][0]["type"], "text");
    assert_eq!(response["content"][0]["text"], "hello");
}

#[test]
fn responses_sse_handles_crlf_delimiters() {
    // 真实 HTTP SSE 按规范使用 \r\n\r\n 分隔事件；take_sse_block 必须同时处理两种分隔符，
    // 否则此路径在任何标准上游（含 Codex OAuth HTTPS 后端）下都会 TransformError。
    let sse = "event: response.output_text.delta\r\n\
data: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"content_index\":0,\"delta\":\"hi\"}\r\n\
\r\n\
event: response.completed\r\n\
data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_crlf\",\"status\":\"completed\",\"model\":\"gpt-5.4\",\"output\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":1}}}\r\n\
\r\n";

    let response = responses_message(sse).unwrap();

    assert_eq!(response["id"], "resp_crlf");
    assert_eq!(response["content"][0]["type"], "text");
    assert_eq!(response["content"][0]["text"], "hi");
}

#[test]
fn responses_sse_returns_err_on_response_failed() {
    let sse = "event: response.failed\n\
data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"upstream blew up\"}}}\n\n";

    let err = responses_message(sse).unwrap_err();
    match err {
        ProxyError::TransformError(msg) => assert!(msg.contains("upstream blew up")),
        other => panic!("expected TransformError, got {other:?}"),
    }
}

#[test]
fn responses_sse_errors_when_no_completed_event() {
    let sse = "event: response.output_item.done\n\
data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\"}}\n\n";

    assert!(responses_message(sse).is_err());
}

#[test]
fn responses_sse_done_only_message_keeps_its_text() {
    // Gateways that send only the done snapshot (no deltas): the text comes
    // from the item, as the legacy aggregator took it.
    let sse = r#"event: response.output_item.done
data: {"type":"response.output_item.done","item":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"hello"}]}}

event: response.completed
data: {"type":"response.completed","response":{"id":"resp_1","status":"completed","model":"gpt-5.4","output":[],"usage":{"input_tokens":10,"output_tokens":2}}}

"#;

    let response = responses_message(sse).unwrap();

    assert_eq!(response["id"], "resp_1");
    assert_eq!(response["content"][0]["type"], "text");
    assert_eq!(response["content"][0]["text"], "hello");
}

#[test]
fn responses_sse_done_only_with_crlf_delimiters() {
    let sse = "event: response.output_item.done\r\n\
data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"hi\"}]}}\r\n\
\r\n\
event: response.completed\r\n\
data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_crlf\",\"status\":\"completed\",\"model\":\"gpt-5.4\",\"output\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":1}}}\r\n\
\r\n";

    let response = responses_message(sse).unwrap();

    assert_eq!(response["id"], "resp_crlf");
    assert_eq!(response["content"][0]["type"], "text");
    assert_eq!(response["content"][0]["text"], "hi");
}

#[test]
fn responses_sse_done_only_function_call_keeps_its_arguments() {
    let sse = r#"event: response.output_item.done
data: {"type":"response.output_item.done","output_index":0,"item":{"id":"fc_1","type":"function_call","call_id":"call_1","name":"get_weather","arguments":"{\"city\":\"Paris\"}"}}

event: response.completed
data: {"type":"response.completed","response":{"id":"resp_fc","status":"completed","model":"gpt-5.4","output":[]}}

"#;

    let response = responses_message(sse).unwrap();

    assert_eq!(response["content"][0]["type"], "tool_use");
    assert_eq!(response["content"][0]["id"], "call_1");
    assert_eq!(response["content"][0]["name"], "get_weather");
    assert_eq!(response["content"][0]["input"]["city"], "Paris");
    assert_eq!(response["stop_reason"], "tool_use");
}

#[test]
fn responses_sse_completed_only_output_is_kept() {
    // No item events at all: the items inside response.completed are used.
    let sse = r#"event: response.completed
data: {"type":"response.completed","response":{"id":"resp_c","status":"completed","model":"gpt-5.4","output":[{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"output_text","text":"only here"}]}]}}

"#;

    let response = responses_message(sse).unwrap();

    assert_eq!(response["content"][0]["text"], "only here");
}

#[test]
fn responses_sse_prefers_deltas_over_the_done_snapshot() {
    let sse = r#"event: response.output_item.added
data: {"type":"response.output_item.added","output_index":0,"item":{"id":"msg_1","type":"message","role":"assistant","content":[]}}

event: response.output_text.delta
data: {"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"streamed"}

event: response.output_item.done
data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"output_text","text":"snapshot"}]}}

event: response.completed
data: {"type":"response.completed","response":{"id":"resp_d","status":"completed","model":"gpt-5.4","output":[]}}

"#;

    let response = responses_message(sse).unwrap();

    assert_eq!(response["content"].as_array().unwrap().len(), 1);
    assert_eq!(response["content"][0]["text"], "streamed");
}

use super::*;

#[test]
fn test_responses_to_anthropic_simple() {
    let input = json!({
        "id": "resp_123",
        "object": "response",
        "status": "completed",
        "model": "gpt-4o",
        "output": [{
            "type": "message",
            "id": "msg_123",
            "role": "assistant",
            "content": [{"type": "output_text", "text": "Hello!"}]
        }],
        "usage": {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15}
    });

    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["id"], "resp_123");
    assert_eq!(result["type"], "message");
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(result["content"][0]["text"], "Hello!");
    assert_eq!(result["stop_reason"], "end_turn");
    assert_eq!(result["usage"]["input_tokens"], 10);
    assert_eq!(result["usage"]["output_tokens"], 5);
}

#[test]
fn test_responses_to_anthropic_with_function_call() {
    let input = json!({
        "id": "resp_123",
        "object": "response",
        "status": "completed",
        "model": "gpt-4o",
        "output": [{
            "type": "function_call",
            "id": "fc_123",
            "call_id": "call_123",
            "name": "get_weather",
            "arguments": "{\"location\": \"Tokyo\"}",
            "status": "completed"
        }],
        "usage": {"input_tokens": 10, "output_tokens": 15}
    });

    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "tool_use");
    assert_eq!(result["content"][0]["id"], "call_123");
    assert_eq!(result["content"][0]["name"], "get_weather");
    assert_eq!(result["content"][0]["input"]["location"], "Tokyo");
    assert_eq!(result["stop_reason"], "tool_use");
}

#[test]
fn test_completed_function_call_empty_arguments_normalizes_to_object() {
    let input = json!({
        "id": "resp_empty_args",
        "status": "completed",
        "model": "gpt-5.6",
        "output": [{
            "type": "function_call",
            "call_id": "call_1",
            "name": "ping",
            "arguments": ""
        }],
        "usage": {"input_tokens": 10, "output_tokens": 2}
    });
    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["input"], json!({}));
}

#[test]
fn test_incomplete_function_call_invalid_arguments_uses_empty_object() {
    let input = json!({
        "id": "resp_partial_args",
        "status": "incomplete",
        "incomplete_details": {"reason": "max_output_tokens"},
        "model": "gpt-5.6",
        "output": [{
            "type": "function_call",
            "call_id": "call_1",
            "name": "dangerous_tool",
            "arguments": "{\"path\":"
        }],
        "usage": {"input_tokens": 10, "output_tokens": 2}
    });
    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "tool_use");
    assert_eq!(result["content"][0]["input"], json!({}));
    assert_eq!(result["stop_reason"], "max_tokens");
}

#[test]
fn test_completed_function_call_invalid_arguments_is_error() {
    let input = json!({
        "id": "resp_bad_args",
        "status": "completed",
        "model": "gpt-5.6",
        "output": [{
            "type": "function_call",
            "call_id": "call_1",
            "name": "broken_tool",
            "arguments": "{\"path\":"
        }],
        "usage": {"input_tokens": 10, "output_tokens": 2}
    });
    assert!(matches!(
        responses_to_anthropic(input),
        Err(ProxyError::TransformError(_))
    ));
}

#[test]
fn test_responses_to_anthropic_read_drops_empty_pages() {
    let input = json!({
        "id": "resp_read",
        "object": "response",
        "status": "completed",
        "model": "gpt-5.5",
        "output": [{
            "type": "function_call",
            "id": "fc_read",
            "call_id": "call_read",
            "name": "Read",
            "arguments": "{\"file_path\":\"/tmp/demo.py\",\"limit\":2000,\"offset\":0,\"pages\":\"\"}",
            "status": "completed"
        }]
    });

    let result = responses_to_anthropic(input).unwrap();
    let tool_input = &result["content"][0]["input"];

    assert_eq!(result["content"][0]["type"], "tool_use");
    assert_eq!(result["content"][0]["name"], "Read");
    assert_eq!(tool_input["file_path"], "/tmp/demo.py");
    assert_eq!(tool_input["limit"], 2000);
    assert_eq!(tool_input["offset"], 0);
    assert!(tool_input.get("pages").is_none());
}

#[test]
fn test_responses_to_anthropic_preserves_empty_strings_for_other_tools() {
    let input = json!({
        "id": "resp_other",
        "object": "response",
        "status": "completed",
        "model": "gpt-5.5",
        "output": [{
            "type": "function_call",
            "id": "fc_other",
            "call_id": "call_other",
            "name": "search",
            "arguments": "{\"query\":\"\"}",
            "status": "completed"
        }]
    });

    let result = responses_to_anthropic(input).unwrap();

    assert_eq!(result["content"][0]["input"]["query"], "");
}

#[test]
fn test_responses_to_anthropic_with_refusal_block() {
    let input = json!({
        "id": "resp_123",
        "status": "completed",
        "model": "gpt-4o",
        "output": [{
            "type": "message",
            "content": [{"type": "refusal", "refusal": "I can't help with that."}]
        }],
        "usage": {"input_tokens": 10, "output_tokens": 5}
    });

    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(result["content"][0]["text"], "I can't help with that.");
    assert_eq!(result["stop_reason"], "end_turn");
}

#[test]
fn test_responses_to_anthropic_with_reasoning() {
    let input = json!({
        "id": "resp_123",
        "object": "response",
        "status": "completed",
        "model": "gpt-4o",
        "output": [
            {
                "type": "reasoning",
                "id": "rs_123",
                "summary": [
                    {"type": "summary_text", "text": "Thinking about the problem..."}
                ]
            },
            {
                "type": "message",
                "id": "msg_123",
                "role": "assistant",
                "content": [{"type": "output_text", "text": "The answer is 42"}]
            }
        ],
        "usage": {"input_tokens": 10, "output_tokens": 20}
    });

    let result = responses_to_anthropic(input).unwrap();
    // Should have thinking + text
    assert_eq!(result["content"][0]["type"], "thinking");
    assert_eq!(
        result["content"][0]["thinking"],
        "Thinking about the problem..."
    );
    assert_eq!(result["content"][1]["type"], "text");
    assert_eq!(result["content"][1]["text"], "The answer is 42");
}

#[test]
fn test_encrypted_reasoning_round_trips_through_anthropic_history() {
    let original = json!({
        "type": "reasoning",
        "id": "rs_123",
        "summary": [{"type": "summary_text", "text": "Need a tool."}],
        "encrypted_content": "opaque-ciphertext"
    });
    let response = json!({
        "id": "resp_123",
        "status": "completed",
        "model": "gpt-5.6",
        "output": [original.clone()],
        "usage": {"input_tokens": 10, "output_tokens": 2}
    });

    let anthropic = responses_to_anthropic(response).unwrap();
    let thinking = anthropic["content"][0].clone();
    assert_eq!(thinking["type"], "thinking");
    assert!(thinking["signature"]
        .as_str()
        .is_some_and(|value| value.starts_with("ccswitch-openai-reasoning-v1:")));

    let replay = anthropic_to_responses(
        json!({
            "model": "gpt-5.6",
            "messages": [{"role": "assistant", "content": [
                thinking,
                {"type": "tool_use", "id": "call_1", "name": "lookup", "input": {}}
            ]}]
        }),
        None,
        true,
        false,
    )
    .unwrap();
    assert_eq!(replay["input"][0], original);
    assert_eq!(replay["input"][1]["type"], "function_call");
}

#[test]
fn test_reasoning_only_assistant_turn_is_not_replayed() {
    let item = json!({
        "type": "reasoning",
        "id": "rs_orphan",
        "summary": [],
        "encrypted_content": "opaque"
    });
    let block =
        super::super::super::reasoning_bridge::anthropic_block_from_openai_reasoning_item(&item)
            .unwrap();
    let replay = anthropic_to_responses(
        json!({
            "model": "gpt-5.6",
            "messages": [
                {"role": "assistant", "content": [block]},
                {"role": "user", "content": "continue"}
            ]
        }),
        None,
        true,
        false,
    )
    .unwrap();

    assert_eq!(replay["input"].as_array().unwrap().len(), 1);
    assert_eq!(replay["input"][0]["role"], "user");
}

#[test]
fn test_responses_failed_status_is_not_silent_empty_success() {
    let input = json!({
        "id": "resp_failed",
        "status": "failed",
        "error": {"type": "server_error", "message": "backend exploded"},
        "output": [],
        "usage": {"input_tokens": 10, "output_tokens": 0}
    });

    let error = responses_to_anthropic(input).unwrap_err();
    assert!(
        matches!(error, ProxyError::TransformError(message) if message.contains("backend exploded"))
    );
}

#[test]
fn test_responses_error_envelope_preserves_upstream_message() {
    let input = json!({
        "error": {"type": "rate_limit_error", "message": "too many requests"}
    });

    let error = responses_to_anthropic(input).unwrap_err();
    assert!(
        matches!(error, ProxyError::TransformError(message) if message.contains("too many requests"))
    );
}

#[test]
fn test_responses_cancelled_status_is_not_end_turn() {
    let input = json!({
        "id": "resp_cancelled",
        "status": "cancelled",
        "output": []
    });

    let error = responses_to_anthropic(input).unwrap_err();
    assert!(matches!(error, ProxyError::TransformError(message) if message.contains("cancelled")));
}

#[test]
fn test_responses_to_anthropic_incomplete_status() {
    let input = json!({
        "id": "resp_123",
        "status": "incomplete",
        "model": "gpt-4o",
        "output": [{
            "type": "message",
            "content": [{"type": "output_text", "text": "Partial..."}]
        }],
        "usage": {"input_tokens": 10, "output_tokens": 4096}
    });

    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["stop_reason"], "max_tokens");
}

#[test]
fn test_responses_to_anthropic_incomplete_non_token_reason() {
    let input = json!({
        "id": "resp_123",
        "status": "incomplete",
        "incomplete_details": {"reason": "content_filter"},
        "model": "gpt-4o",
        "output": [{
            "type": "message",
            "content": [{"type": "output_text", "text": "Blocked"}]
        }],
        "usage": {"input_tokens": 10, "output_tokens": 1}
    });

    let result = responses_to_anthropic(input).unwrap();
    assert_eq!(result["stop_reason"], "end_turn");
}

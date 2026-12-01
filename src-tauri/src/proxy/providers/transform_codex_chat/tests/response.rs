use super::*;

#[test]
fn chat_response_to_responses_maps_text_tool_calls_and_usage() {
    let input = json!({
        "id": "chatcmpl_1",
        "object": "chat.completion",
        "created": 123,
        "model": "gpt-5.4",
        "choices": [{
            "message": {
                "role": "assistant",
                "reasoning_content": "I should check the weather before answering.",
                "content": "Let me check.",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "get_weather",
                        "arguments": "{\"city\":\"Tokyo\"}"
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": {
            "prompt_tokens": 10,
            "completion_tokens": 5,
            "total_tokens": 15,
            "prompt_tokens_details": {"cached_tokens": 3, "cache_write_tokens": 2}
        }
    });

    let result = chat_completion_to_response(input).unwrap();

    assert_eq!(result["id"], "resp_chatcmpl_1");
    assert_eq!(result["status"], "completed");
    assert_eq!(result["output"][0]["type"], "reasoning");
    assert_eq!(
        result["output"][0]["summary"][0]["text"],
        "I should check the weather before answering."
    );
    assert_eq!(result["output"][1]["type"], "message");
    assert_eq!(result["output"][1]["content"][0]["text"], "Let me check.");
    assert_eq!(result["output"][2]["type"], "function_call");
    assert_eq!(result["output"][2]["call_id"], "call_1");
    assert_eq!(
        result["output"][2]["reasoning_content"],
        "I should check the weather before answering."
    );
    assert_eq!(result["usage"]["input_tokens"], 10);
    assert_eq!(result["usage"]["output_tokens"], 5);
    assert_eq!(result["usage"]["input_tokens_details"]["cached_tokens"], 3);
    assert_eq!(
        result["usage"]["input_tokens_details"]["cache_write_tokens"],
        2
    );
}

#[test]
fn chat_response_to_responses_restores_loaded_namespace_tool_call() {
    let request = json!({
        "model": "gpt-5.4",
        "tools": [{"type": "tool_search"}],
        "input": [{
            "type": "tool_search_output",
            "call_id": "call_tool_search_1",
            "status": "completed",
            "execution": "client",
            "tools": [{
                "type": "namespace",
                "name": "mcp__codex_apps__gmail",
                "description": "Find and reference emails from your inbox.",
                "tools": [{
                    "type": "function",
                    "name": "_search_emails",
                    "description": "Search Gmail for emails matching a query.",
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "query": {"type": "string"},
                            "label_ids": {"type": "array", "items": {"type": "string"}},
                            "max_results": {"type": "integer"}
                        }
                    }
                }]
            }]
        }]
    });
    let context = build_codex_tool_context_from_request(&request);
    let chat = json!({
        "id": "chatcmpl_gmail",
        "object": "chat.completion",
        "created": 123,
        "model": "gpt-5.4",
        "choices": [{
            "message": {
                "role": "assistant",
                "tool_calls": [{
                    "id": "call_gmail",
                    "type": "function",
                    "function": {
                        "name": "mcp__codex_apps__gmail___search_emails",
                        "arguments": "{\"query\":\"-in:spam -in:trash\",\"label_ids\":[\"UNREAD\"],\"max_results\":5}"
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }]
    });

    let result = chat_completion_to_response_with_context(chat, &context).unwrap();

    assert_eq!(result["output"][0]["type"], "function_call");
    assert_eq!(result["output"][0]["call_id"], "call_gmail");
    assert_eq!(result["output"][0]["namespace"], "mcp__codex_apps__gmail");
    assert_eq!(result["output"][0]["name"], "_search_emails");
    assert_eq!(
        result["output"][0]["arguments"],
        r#"{"label_ids":["UNREAD"],"max_results":5,"query":"-in:spam -in:trash"}"#
    );
}

#[test]
fn chat_response_to_responses_restores_tool_search_call() {
    let request = json!({
        "model": "gpt-5.4",
        "tools": [{"type": "tool_search"}],
        "input": "Find tools."
    });
    let context = build_codex_tool_context_from_request(&request);
    let chat = json!({
        "id": "chatcmpl_tool_search",
        "object": "chat.completion",
        "created": 123,
        "model": "gpt-5.4",
        "choices": [{
            "message": {
                "role": "assistant",
                "tool_calls": [{
                    "id": "call_tool_search_1",
                    "type": "function",
                    "function": {
                        "name": "tool_search",
                        "arguments": "{\"query\":\"Gmail search emails\",\"limit\":10}"
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }]
    });

    let result = chat_completion_to_response_with_context(chat, &context).unwrap();

    assert_eq!(result["output"][0]["type"], "tool_search_call");
    assert_eq!(result["output"][0]["call_id"], "call_tool_search_1");
    assert_eq!(result["output"][0]["execution"], "client");
    assert_eq!(
        result["output"][0]["arguments"]["query"],
        "Gmail search emails"
    );
    assert_eq!(result["output"][0]["arguments"]["limit"], 10);
}

#[test]
fn chat_response_to_responses_restores_custom_tool_call() {
    let request = json!({
        "model": "gpt-5.4",
        "tools": [{"type": "custom", "name": "apply_patch"}],
        "input": "Patch it."
    });
    let context = build_codex_tool_context_from_request(&request);
    let chat = json!({
        "id": "chatcmpl_custom",
        "object": "chat.completion",
        "created": 123,
        "model": "gpt-5.4",
        "choices": [{
            "message": {
                "role": "assistant",
                "tool_calls": [{
                    "id": "call_patch",
                    "type": "function",
                    "function": {
                        "name": "apply_patch",
                        "arguments": "{\"input\":\"*** Begin Patch\\n*** End Patch\"}"
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }]
    });

    let result = chat_completion_to_response_with_context(chat, &context).unwrap();

    assert_eq!(result["output"][0]["type"], "custom_tool_call");
    assert_eq!(result["output"][0]["id"], "ctc_call_patch");
    assert_eq!(result["output"][0]["call_id"], "call_patch");
    assert_eq!(result["output"][0]["name"], "apply_patch");
    assert_eq!(
        result["output"][0]["input"],
        "*** Begin Patch\n*** End Patch"
    );
}

#[test]
fn chat_response_to_responses_canonicalizes_json_string_tool_arguments() {
    let input = json!({
        "id": "chatcmpl_args",
        "object": "chat.completion",
        "created": 123,
        "model": "gpt-5.4",
        "choices": [{
            "message": {
                "role": "assistant",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "lookup",
                        "arguments": "{ \"b\": 2, \"a\": 1 }"
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }]
    });

    let result = chat_completion_to_response(input).unwrap();

    assert_eq!(result["output"][0]["type"], "function_call");
    assert_eq!(result["output"][0]["arguments"], r#"{"a":1,"b":2}"#);
}

#[test]
fn chat_response_to_responses_splits_inline_think_content() {
    let input = json!({
        "id": "chatcmpl_think",
        "object": "chat.completion",
        "created": 123,
        "model": "MiniMax-M2.7",
        "choices": [{
            "message": {
                "role": "assistant",
                "content": "<think>\nI should answer with pong.\n</think>\n\npong"
            },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 10,
            "completion_tokens": 20,
            "total_tokens": 30,
            "completion_tokens_details": {"reasoning_tokens": 18}
        }
    });

    let result = chat_completion_to_response(input).unwrap();

    assert_eq!(result["output"][0]["type"], "reasoning");
    assert_eq!(
        result["output"][0]["summary"][0]["text"],
        "I should answer with pong."
    );
    assert_eq!(result["output"][1]["type"], "message");
    assert_eq!(result["output"][1]["content"][0]["text"], "pong");
    assert_eq!(
        result["usage"]["output_tokens_details"]["reasoning_tokens"],
        18
    );
}

#[test]
fn chat_response_length_maps_to_incomplete_response() {
    let input = json!({
        "id": "chatcmpl_2",
        "model": "gpt-5.4",
        "choices": [{
            "message": {"role": "assistant", "content": "partial"},
            "finish_reason": "length"
        }]
    });

    let result = chat_completion_to_response(input).unwrap();

    assert_eq!(result["status"], "incomplete");
    assert_eq!(result["incomplete_details"]["reason"], "max_output_tokens");
}

#[test]
fn chat_error_to_response_error_normalizes_standard_openai_shape() {
    let input = json!({
        "error": {
            "message": "Invalid API key",
            "type": "invalid_request_error",
            "code": "invalid_api_key",
            "param": "api_key"
        }
    });

    let result = chat_error_to_response_error(Some(&input));

    assert_eq!(result["error"]["message"], "Invalid API key");
    assert_eq!(result["error"]["type"], "invalid_request_error");
    assert_eq!(result["error"]["code"], "invalid_api_key");
    assert_eq!(result["error"]["param"], "api_key");
}

#[test]
fn chat_error_to_response_error_normalizes_minimax_base_resp() {
    // MiniMax 把错误塞在 base_resp 里，code 是数字而不是字符串
    let input = json!({
        "base_resp": {
            "status_code": 2013,
            "status_msg": "invalid params, chat content has invalid message role: system"
        }
    });

    let result = chat_error_to_response_error(Some(&input));

    assert_eq!(
        result["error"]["message"],
        "invalid params, chat content has invalid message role: system"
    );
    assert_eq!(result["error"]["code"], 2013);
    // type 没有显式给出，应该回落到 upstream_error
    assert_eq!(result["error"]["type"], "upstream_error");
}

#[test]
fn chat_error_to_response_error_handles_plain_text_body() {
    let input = json!("Upstream timeout");

    let result = chat_error_to_response_error(Some(&input));

    assert_eq!(result["error"]["message"], "Upstream timeout");
    assert_eq!(result["error"]["type"], "upstream_error");
    assert!(result["error"]["code"].is_null());
    assert!(result["error"]["param"].is_null());
}

#[test]
fn chat_error_to_response_error_handles_missing_body() {
    let result = chat_error_to_response_error(None);

    assert_eq!(
        result["error"]["message"],
        "Upstream returned an empty error response"
    );
    assert_eq!(result["error"]["type"], "upstream_error");
}

#[test]
fn chat_error_to_response_error_falls_back_to_detail_field() {
    // 部分中转把错误塞在顶层 detail 字段（OpenAI 兼容层常见）
    let input = json!({
        "detail": "rate limit exceeded"
    });

    let result = chat_error_to_response_error(Some(&input));

    assert_eq!(result["error"]["message"], "rate limit exceeded");
    assert_eq!(result["error"]["type"], "upstream_error");
}

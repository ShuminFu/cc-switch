//! Second half of the `transform_codex_chat.rs` tests (CCS-607).

use super::*;

#[test]
fn responses_request_to_chat_attaches_trailing_reasoning_to_tool_call_message() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "read_file",
                "arguments": "{\"path\":\"README.md\"}"
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "Readme content"
            },
            {
                "type": "reasoning",
                "summary": "Need to read a file."
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["tool_calls"][0]["id"], "call_1");
    assert_eq!(messages[0]["reasoning_content"], "Need to read a file.");
    assert_eq!(messages[1]["role"], "tool");
}

#[test]
fn responses_request_to_chat_attaches_reasoning_forward_to_following_assistant() {
    // 回归：reasoning 必须前向附挂到其后的 assistant 消息，不得回溯拼进
    // 上一条 assistant。此前多轮序列 [r1, m1, r2, m2] 中 r2 会被拼到 m1
    // 尾部、 m2 丢失 reasoning_content，思考型模型（kimi 等）因此中途"断片"。
    let input = json!({
        "model": "kimi-k2-thinking",
        "input": [
            {
                "type": "reasoning",
                "summary": [{"type": "summary_text", "text": "first thought"}]
            },
            {
                "type": "message",
                "role": "assistant",
                "content": "First answer."
            },
            {
                "type": "reasoning",
                "summary": [{"type": "summary_text", "text": "second thought"}]
            },
            {
                "type": "message",
                "role": "assistant",
                "content": "Second answer."
            },
            {
                "role": "user",
                "content": "Continue"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "First answer.");
    assert_eq!(messages[0]["reasoning_content"], "first thought");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["content"], "Second answer.");
    assert_eq!(messages[1]["reasoning_content"], "second thought");
    assert_eq!(messages[2]["role"], "user");
    assert!(messages[2].get("reasoning_content").is_none());
}

#[test]
fn responses_request_to_chat_keeps_reasoning_on_final_answer_after_tool_call() {
    // 回归（Kimi 契约）：[reasoning, function_call, output, reasoning, message]
    // 最后一个纯文本 assistant 必须保留自己的 reasoning_content，且该 reasoning
    // 不得被回溯拼进前面的 tool-call 消息（否则上游历史里 tool-call 消息的思考
    // 被污染、最终答复消息反而没有 reasoning_content）。
    let input = json!({
        "model": "kimi-k2-thinking",
        "input": [
            {
                "type": "reasoning",
                "summary": [{"type": "summary_text", "text": "need to read a file"}]
            },
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "read_file",
                "arguments": "{\"path\":\"README.md\"}"
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "Readme content"
            },
            {
                "type": "reasoning",
                "summary": [{"type": "summary_text", "text": "now I can answer"}]
            },
            {
                "type": "message",
                "role": "assistant",
                "content": "The file says hello."
            },
            {
                "role": "user",
                "content": "Continue"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["tool_calls"][0]["id"], "call_1");
    assert_eq!(messages[0]["reasoning_content"], "need to read a file");
    assert_eq!(messages[1]["role"], "tool");
    assert_eq!(messages[2]["role"], "assistant");
    assert_eq!(messages[2]["content"], "The file says hello.");
    assert_eq!(messages[2]["reasoning_content"], "now I can answer");
    assert_eq!(messages[3]["role"], "user");
    assert!(messages[3].get("reasoning_content").is_none());
}

#[test]
fn responses_request_to_chat_keeps_multiple_tool_calls_adjacent_to_outputs() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "read_file",
                "arguments": "{\"path\":\"README.md\"}"
            },
            {
                "type": "function_call",
                "call_id": "call_2",
                "name": "list_files",
                "arguments": "{\"path\":\"src\"}"
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "Readme content"
            },
            {
                "type": "function_call_output",
                "call_id": "call_2",
                "output": ["main.rs", "lib.rs"]
            },
            {
                "role": "user",
                "content": "Continue"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["tool_calls"][0]["id"], "call_1");
    assert_eq!(messages[0]["tool_calls"][1]["id"], "call_2");
    assert_eq!(messages[1]["role"], "tool");
    assert_eq!(messages[1]["tool_call_id"], "call_1");
    assert_eq!(messages[2]["role"], "tool");
    assert_eq!(messages[2]["tool_call_id"], "call_2");
    assert_eq!(messages[2]["content"], "[\"main.rs\",\"lib.rs\"]");
    assert_eq!(messages[3]["role"], "user");
}

#[test]
fn responses_request_to_chat_canonicalizes_json_string_tool_payloads() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "lookup",
                "arguments": "{ \"b\": 2, \"a\": 1 }"
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "{ \"z\": true, \"a\": [2, 1] }"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(
        messages[0]["tool_calls"][0]["function"]["arguments"],
        r#"{"a":1,"b":2}"#
    );
    assert_eq!(messages[1]["content"], r#"{"a":[2,1],"z":true}"#);
}

#[test]
fn responses_request_to_chat_preserves_plain_text_tool_output() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "read_file",
                "arguments": "not json"
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "plain text result"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(
        messages[0]["tool_calls"][0]["function"]["arguments"],
        "not json"
    );
    assert_eq!(messages[1]["content"], "plain text result");
}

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
// Regression tests for tool_choice without tools guard
// https://github.com/farion1231/cc-switch/issues/3557

#[test]
fn responses_request_to_chat_drops_tool_choice_when_no_tools() {
    // When tools is absent from the request, tool_choice must be dropped
    // to avoid 503/400 from strict OpenAI-compatible upstreams.
    let input = json!({
        "model": "qwen3-7-max",
        "tool_choice": "auto",
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_none(),
        "tool_choice should be dropped when tools is absent"
    );
    assert!(result.get("tools").is_none(), "tools should be absent");
    assert_eq!(result["model"], "qwen3-7-max");
}

#[test]
fn responses_request_to_chat_drops_tool_choice_when_tools_empty_array() {
    // When tools is an empty array, tool_choice must be dropped.
    let input = json!({
        "model": "gpt-5.4",
        "tools": [],
        "tool_choice": "auto",
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_none(),
        "tool_choice should be dropped when tools is empty"
    );
    assert!(
        result.get("tools").is_none(),
        "tools should be absent when input tools was empty"
    );
}

#[test]
fn responses_request_to_chat_drops_parallel_tool_calls_when_no_tools() {
    // parallel_tool_calls must also be dropped when tools is absent,
    // as it is part of EXTRA_CHAT_PASSTHROUGH_FIELDS.
    let input = json!({
        "model": "gpt-5.4",
        "tool_choice": "auto",
        "parallel_tool_calls": true,
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_none(),
        "tool_choice should be dropped"
    );
    assert!(
        result.get("parallel_tool_calls").is_none(),
        "parallel_tool_calls should be dropped"
    );
    assert!(result.get("tools").is_none(), "tools should be absent");
}

#[test]
fn responses_request_to_chat_drops_tool_choice_when_all_tools_filtered() {
    // When all tools are filtered out (e.g., missing name), tool_choice must be dropped.
    let input = json!({
        "model": "gpt-5.4",
        "tools": [
            {"type": "function"}
        ],
        "tool_choice": "auto",
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_none(),
        "tool_choice should be dropped when all tools filtered"
    );
    assert!(
        result.get("tools").is_none(),
        "tools should be absent when all filtered"
    );
}

#[test]
fn responses_request_to_chat_keeps_tool_choice_when_tools_present() {
    // When tools is present and non-empty, tool_choice must be preserved.
    let input = json!({
        "model": "gpt-5.4",
        "tools": [{
            "type": "function",
            "name": "get_weather",
            "description": "Get weather",
            "parameters": {"type": "object"}
        }],
        "tool_choice": "auto",
        "parallel_tool_calls": true,
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_some(),
        "tool_choice should be kept when tools present"
    );
    assert_eq!(result["tool_choice"], "auto");
    assert!(
        result.get("parallel_tool_calls").is_some(),
        "parallel_tool_calls should be kept"
    );
    assert_eq!(result["parallel_tool_calls"], true);
    assert!(
        result
            .get("tools")
            .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty())),
        "tools should be present"
    );
    assert_eq!(result["tools"][0]["function"]["name"], "get_weather");
}

#[test]
fn responses_request_to_chat_keeps_tool_choice_function_when_tools_present() {
    // When tools is present, function-type tool_choice must be preserved and mapped.
    let input = json!({
        "model": "gpt-5.4",
        "tools": [{
            "type": "function",
            "name": "get_weather",
            "description": "Get weather",
            "parameters": {"type": "object"}
        }],
        "tool_choice": {"type": "function", "name": "get_weather"},
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_some(),
        "tool_choice should be kept"
    );
    assert_eq!(result["tool_choice"]["type"], "function");
    assert_eq!(result["tool_choice"]["function"]["name"], "get_weather");
}

#[test]
fn responses_request_to_chat_no_tool_choice_no_tools_stays_clean() {
    // When neither tool_choice nor tools are present, the output should be clean.
    let input = json!({
        "model": "gpt-5.4",
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_none(),
        "tool_choice should be absent"
    );
    assert!(result.get("tools").is_none(), "tools should be absent");
    assert!(
        result.get("parallel_tool_calls").is_none(),
        "parallel_tool_calls should be absent"
    );
}

#[test]
fn responses_request_to_chat_tool_choice_none_dropped_when_no_tools() {
    // Even tool_choice: "none" should be dropped when tools is absent,
    // because strict upstreams reject the combination regardless of value.
    let input = json!({
        "model": "gpt-5.4",
        "tool_choice": "none",
        "input": "hi"
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_none(),
        "tool_choice 'none' should be dropped when no tools"
    );
}

#[test]
fn responses_request_to_chat_tool_search_output_provides_tools_keeps_tool_choice() {
    // When tool_search_output in input provides tools, tool_choice should be kept.
    let input = json!({
        "model": "gpt-5.4",
        "tool_choice": "auto",
        "input": [{
            "type": "tool_search_output",
            "call_id": "call_ts_1",
            "status": "completed",
            "execution": "client",
            "tools": [{
                "type": "function",
                "name": "search_docs",
                "description": "Search documentation.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string"}
                    }
                }
            }]
        }]
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(
        result.get("tool_choice").is_some(),
        "tool_choice should be kept when tool_search_output provides tools"
    );
    assert_eq!(result["tool_choice"], "auto");
    assert!(
        result
            .get("tools")
            .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty())),
        "tools should be present from tool_search_output"
    );
    assert_eq!(result["tools"][0]["function"]["name"], "search_docs");
}

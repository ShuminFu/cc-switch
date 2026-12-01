use super::*;

#[test]
fn chat_response_to_responses_extracts_reasoning_details() {
    let input = json!({
        "id": "chatcmpl_minimax",
        "object": "chat.completion",
        "created": 123,
        "model": "MiniMax-M2.7",
        "choices": [{
            "message": {
                "role": "assistant",
                "reasoning_details": [
                    {"type": "reasoning_text", "text": "Need to inspect the code."}
                ],
                "content": "Done"
            },
            "finish_reason": "stop"
        }]
    });

    let result = chat_completion_to_response(input).unwrap();

    assert_eq!(result["output"][0]["type"], "reasoning");
    assert_eq!(
        result["output"][0]["summary"][0]["text"],
        "Need to inspect the code."
    );
    assert_eq!(result["output"][1]["content"][0]["text"], "Done");
}

#[test]
fn responses_request_to_chat_normalizes_codex_internal_roles() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "message",
                "role": "developer",
                "content": [
                    {"type": "input_text", "text": "Follow project instructions."}
                ]
            },
            {
                "type": "message",
                "role": "latest_reminder",
                "content": "Keep the reply brief."
            },
            {
                "type": "message",
                "role": "unknown_codex_role",
                "content": "Fallback content."
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[0]["content"], "Follow project instructions.");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["content"], "Keep the reply brief.");
    assert_eq!(messages[2]["role"], "user");
    assert_eq!(messages[2]["content"], "Fallback content.");
}

#[test]
fn responses_request_to_chat_merges_mid_stream_system_into_head() {
    let input = json!({
        "model": "MiniMax-M2.7",
        "instructions": "You are Codex.",
        "input": [
            {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "Permissions block"}]},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "AGENTS.md"}]},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "你好"}]},
            {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "Collaboration Mode: Default"}]},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "你好"}]},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "你好"}]}
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    for (idx, msg) in messages.iter().enumerate() {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap();
        if idx == 0 {
            assert_eq!(role, "system", "first message must be system");
        } else {
            assert_ne!(
                role, "system",
                "no system role allowed past index 0 (got at {idx})"
            );
        }
    }

    let head_content = messages[0]["content"].as_str().unwrap();
    assert!(head_content.contains("You are Codex."));
    assert!(head_content.contains("Permissions block"));
    assert!(head_content.contains("Collaboration Mode: Default"));
}

#[test]
fn collapse_system_messages_preserves_non_system_order() {
    let input = vec![
        json!({"role": "system", "content": "S1"}),
        json!({"role": "user", "content": "U1"}),
        json!({"role": "assistant", "content": "A1"}),
        json!({"role": "system", "content": "S2"}),
        json!({"role": "user", "content": "U2"}),
    ];
    let out = crate::proxy::providers::bridge::openai_chat::collapse_system_messages_to_head(input);

    assert_eq!(out.len(), 4);
    assert_eq!(out[0]["role"], "system");
    assert_eq!(out[0]["content"], "S1\n\nS2");
    assert_eq!(out[1]["content"], "U1");
    assert_eq!(out[2]["content"], "A1");
    assert_eq!(out[3]["content"], "U2");
}

#[test]
fn responses_request_to_chat_passes_reasoning_content_back_to_assistant_message() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "reasoning",
                "summary": [
                    {"type": "summary_text", "text": "Need to inspect the repo."}
                ]
            },
            {
                "type": "message",
                "role": "assistant",
                "content": [
                    {"type": "output_text", "text": "I will check the files."}
                ]
            },
            {
                "type": "message",
                "role": "user",
                "content": "Continue"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "I will check the files.");
    assert_eq!(
        messages[0]["reasoning_content"],
        "Need to inspect the repo."
    );
    assert_eq!(messages[1]["role"], "user");
    assert!(messages[1].get("reasoning_content").is_none());
}

#[test]
fn responses_request_to_chat_attaches_trailing_reasoning_to_previous_assistant() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "message",
                "role": "assistant",
                "content": "I checked the files."
            },
            {
                "type": "reasoning",
                "summary": [
                    {"type": "summary_text", "text": "The answer came from README."}
                ]
            },
            {
                "type": "message",
                "role": "user",
                "content": "Continue"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "I checked the files.");
    assert_eq!(
        messages[0]["reasoning_content"],
        "The answer came from README."
    );
    assert_eq!(messages[1]["role"], "user");
    assert!(messages[1].get("reasoning_content").is_none());
}

#[test]
fn responses_request_to_chat_keeps_embedded_assistant_reasoning() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "message",
                "role": "assistant",
                "reasoning_content": "I need to preserve thinking history.",
                "content": "Done."
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "Done.");
    assert_eq!(
        messages[0]["reasoning_content"],
        "I need to preserve thinking history."
    );
}

#[test]
fn responses_request_to_chat_preserves_trailing_reasoning_after_embedded_reasoning() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "message",
                "role": "assistant",
                "reasoning_content": "Embedded thought.",
                "content": "Done."
            },
            {
                "type": "reasoning",
                "summary": [
                    {"type": "summary_text", "text": "Trailing thought."}
                ]
            },
            {
                "type": "message",
                "role": "user",
                "content": "Continue"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "Done.");
    assert_eq!(
        messages[0]["reasoning_content"],
        "Embedded thought.\n\nTrailing thought."
    );
    assert_eq!(messages[1]["role"], "user");
    assert!(messages[1].get("reasoning_content").is_none());
}

#[test]
fn responses_request_to_chat_attaches_reasoning_to_tool_call_message() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "reasoning",
                "summary": "Need to read a file."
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
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["reasoning_content"], "Need to read a file.");
    assert_eq!(messages[0]["tool_calls"][0]["id"], "call_1");
    assert_eq!(messages[1]["role"], "tool");
}

#[test]
fn responses_request_to_chat_recovers_reasoning_from_function_call_item() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "read_file",
                "arguments": "{\"path\":\"README.md\"}",
                "reasoning_content": "Need to read a file."
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "Readme content"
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
fn responses_request_to_chat_injects_placeholder_reasoning_for_bare_tool_call() {
    // 历史恢复 miss 时，带 tool_calls 的 assistant 消息没有任何可用 reasoning，
    // 必须补占位，否则 kimi/Moonshot thinking 模型会拒绝整个请求。
    let input = json!({
        "model": "kimi-k2-thinking",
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
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["tool_calls"][0]["id"], "call_1");
    assert_eq!(messages[0]["reasoning_content"], "tool call");
    assert_eq!(messages[1]["role"], "tool");
}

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

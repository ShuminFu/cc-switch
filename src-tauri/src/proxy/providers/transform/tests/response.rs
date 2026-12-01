use super::*;

#[test]
fn test_openai_to_anthropic_simple() {
    let input = json!({
        "id": "chatcmpl-123",
        "object": "chat.completion",
        "created": 1234567890,
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "Hello!"},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
    });

    let result = openai_to_anthropic(input).unwrap();
    assert_eq!(result["id"], "chatcmpl-123");
    assert_eq!(result["type"], "message");
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(result["content"][0]["text"], "Hello!");
    assert_eq!(result["stop_reason"], "end_turn");
    assert_eq!(result["usage"]["input_tokens"], 10);
    assert_eq!(result["usage"]["output_tokens"], 5);
}

#[test]
fn test_openai_to_anthropic_preserves_id_for_usage_dedup() {
    let input = json!({
        "id": "chatcmpl-claude-compatible",
        "object": "chat.completion",
        "model": "claude-sonnet-4-5",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "Hello!"},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
    });

    let result = openai_to_anthropic(input).unwrap();
    let usage = crate::proxy::usage::parser::TokenUsage::from_claude_response(&result)
        .expect("converted Anthropic response should parse usage");

    assert_eq!(
        usage.message_id.as_deref(),
        Some("chatcmpl-claude-compatible")
    );
    assert_eq!(
        usage.dedup_request_id(),
        "session:chatcmpl-claude-compatible"
    );
}

#[test]
fn test_openai_to_anthropic_with_tool_calls() {
    let input = json!({
        "id": "chatcmpl-123",
        "object": "chat.completion",
        "created": 1234567890,
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_123",
                    "type": "function",
                    "function": {"name": "get_weather", "arguments": "{\"location\": \"Tokyo\"}"}
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
    });

    let result = openai_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "tool_use");
    assert_eq!(result["content"][0]["id"], "call_123");
    assert_eq!(result["content"][0]["name"], "get_weather");
    assert_eq!(result["content"][0]["input"]["location"], "Tokyo");
    assert_eq!(result["stop_reason"], "tool_use");
}

#[test]
fn test_deepseek_reasoning_content_round_trips_for_tool_calls() {
    let upstream_response = json!({
        "id": "chatcmpl-deepseek",
        "object": "chat.completion",
        "created": 1234567890,
        "model": "deepseek-v4-flash",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "reasoning_content": "Need the current date before calling weather.",
                "content": "Let me check the date first.",
                "tool_calls": [{
                    "id": "call_date",
                    "type": "function",
                    "function": {"name": "get_date", "arguments": "{}"}
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
    });

    let anthropic_response = openai_to_anthropic(upstream_response).unwrap();
    assert_eq!(anthropic_response["content"][0]["type"], "thinking");
    assert_eq!(
        anthropic_response["content"][0]["thinking"],
        "Need the current date before calling weather."
    );
    assert_eq!(anthropic_response["content"][1]["type"], "text");
    assert_eq!(anthropic_response["content"][2]["type"], "tool_use");
    assert_eq!(anthropic_response["content"][2]["id"], "call_date");

    let follow_up_request = json!({
        "model": "deepseek-v4-flash",
        "max_tokens": 1024,
        "messages": [{
            "role": "assistant",
            "content": anthropic_response["content"].clone()
        }]
    });
    let replayed = anthropic_to_openai_with_reasoning_content(follow_up_request, true).unwrap();
    let msg = &replayed["messages"][0];

    assert_eq!(
        msg["reasoning_content"],
        "Need the current date before calling weather."
    );
    assert_eq!(msg["tool_calls"][0]["id"], "call_date");
    assert_eq!(msg["tool_calls"][0]["function"]["name"], "get_date");
}

#[test]
fn test_model_passthrough() {
    // 格式转换层只做结构转换，模型映射由上游 proxy::model_mapper 处理
    let input = json!({
        "model": "gpt-4o",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert_eq!(result["model"], "gpt-4o");
}

#[test]
fn test_anthropic_to_openai_does_not_inject_prompt_cache_key() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "messages": [{"role": "user", "content": "Hello"}]
    });

    let result = anthropic_to_openai(input).unwrap();
    assert!(result.get("prompt_cache_key").is_none());
}

#[test]
fn test_anthropic_to_openai_strips_all_cache_control() {
    let input = json!({
        "model": "claude-3-opus",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "System prompt", "cache_control": {"type": "ephemeral"}}
        ],
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": "Hello", "cache_control": {"type": "ephemeral", "ttl": "5m"}}
            ]
        }],
        "tools": [{
            "name": "get_weather",
            "description": "Get weather",
            "input_schema": {"type": "object"},
            "cache_control": {"type": "ephemeral"}
        }]
    });

    let result = anthropic_to_openai(input).unwrap();
    // System message: no cache_control
    assert!(result["messages"][0].get("cache_control").is_none());
    // User message: content simplified to string (no cache_control → flat string)
    assert_eq!(result["messages"][1]["content"], "Hello");
    // Tool: no cache_control
    assert!(result["tools"][0].get("cache_control").is_none());
}

/// 精确复现 Issue #3805 报告的 400 错误场景:
/// GLM/Qwen 等严格校验模型拒绝 cache_control 和 content 数组格式
#[test]
fn test_regression_gh3805_no_cache_control_leak_to_openai() {
    let input = json!({
        "model": "glm-5.1",
        "max_tokens": 1024,
        "system": [
            {"type": "text", "text": "You are helpful.", "cache_control": {"type": "ephemeral"}}
        ],
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "Hello", "cache_control": {"type": "ephemeral"}}
            ]}
        ],
        "tools": [{
            "name": "search",
            "description": "Search the web",
            "input_schema": {"type": "object"},
            "cache_control": {"type": "ephemeral"}
        }]
    });

    let result = anthropic_to_openai(input).unwrap();

    // 验证: messages 中不存在 cache_control
    for (i, msg) in result["messages"].as_array().unwrap().iter().enumerate() {
        assert!(
            msg.get("cache_control").is_none(),
            "messages[{i}] must not have cache_control"
        );
    }

    // 验证: content 中没有 cache_control
    for (i, msg) in result["messages"].as_array().unwrap().iter().enumerate() {
        if let Some(content) = msg.get("content") {
            assert!(
                !content.is_array()
                    || content
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|part| part.get("cache_control").is_none()),
                "messages[{i}] content parts must not have cache_control"
            );
        }
    }

    // 验证: system content 为纯字符串格式（不是数组）
    let sys_msg = &result["messages"][0];
    assert_eq!(sys_msg["role"], "system");
    assert!(
        sys_msg["content"].is_string(),
        "system content must be string, got: {}",
        sys_msg["content"]
    );

    // 验证: user content 为纯字符串格式（不是数组）
    let user_msg = &result["messages"][1];
    assert_eq!(user_msg["role"], "user");
    assert!(
        user_msg["content"].is_string(),
        "user content must be string, got: {}",
        user_msg["content"]
    );

    // 验证: tools 中不存在 cache_control
    if let Some(tools) = result["tools"].as_array() {
        for (i, tool) in tools.iter().enumerate() {
            assert!(
                tool.get("cache_control").is_none(),
                "tools[{i}] must not have cache_control"
            );
        }
    }
}

#[test]
fn test_openai_to_anthropic_with_cache_tokens() {
    let input = json!({
        "id": "chatcmpl-123",
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "Hello!"},
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 50,
            "prompt_tokens_details": {
                "cached_tokens": 80
            }
        }
    });

    let result = openai_to_anthropic(input).unwrap();
    // prompt_tokens(100) 含 cached(80)，转换后 input 应为 fresh = 100 - 80 = 20
    assert_eq!(result["usage"]["input_tokens"], 20);
    assert_eq!(result["usage"]["output_tokens"], 50);
    assert_eq!(result["usage"]["cache_read_input_tokens"], 80);
}

#[test]
fn test_openai_to_anthropic_with_direct_cache_fields() {
    let input = json!({
        "id": "chatcmpl-123",
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "Hello!"},
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 50,
            "cache_read_input_tokens": 60,
            "cache_creation_input_tokens": 20
        }
    });

    let result = openai_to_anthropic(input).unwrap();
    // cache_read(60)+cache_creation(20) 均从 prompt(100) 扣除，fresh = 100 - 60 - 20 = 20
    // 守恒：input(20) + cache_read(60) + cache_creation(20) == prompt(100)
    assert_eq!(result["usage"]["input_tokens"], 20);
    assert_eq!(result["usage"]["cache_read_input_tokens"], 60);
    assert_eq!(result["usage"]["cache_creation_input_tokens"], 20);
}

#[test]
fn test_openai_to_anthropic_clamps_input_when_cache_exceeds_prompt() {
    // prompt(100) < cache_read(60)+cache_creation(50)=110：saturating 钳到 0，防下溢。
    // 钉桩：阻止未来把 saturating_sub 误改成普通减法(debug panic / release wrap)。
    let input = json!({
        "id": "chatcmpl-uf",
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "x"},
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 10,
            "cache_read_input_tokens": 60,
            "cache_creation_input_tokens": 50
        }
    });
    let result = openai_to_anthropic(input).unwrap();
    assert_eq!(result["usage"]["input_tokens"], 0);
    assert_eq!(result["usage"]["cache_read_input_tokens"], 60);
    assert_eq!(result["usage"]["cache_creation_input_tokens"], 50);
}

#[test]
fn test_openai_to_anthropic_finish_reason_content_filter_maps_end_turn() {
    let input = json!({
        "id": "chatcmpl-123",
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "Blocked"},
            "finish_reason": "content_filter"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 1}
    });

    let result = openai_to_anthropic(input).unwrap();
    assert_eq!(result["stop_reason"], "end_turn");
}

#[test]
fn test_openai_to_anthropic_with_legacy_function_call() {
    let input = json!({
        "id": "chatcmpl-123",
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": null,
                "function_call": {
                    "name": "get_weather",
                    "arguments": "{\"location\":\"Tokyo\"}"
                }
            },
            "finish_reason": "function_call"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5}
    });

    let result = openai_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "tool_use");
    assert_eq!(result["content"][0]["name"], "get_weather");
    assert_eq!(result["content"][0]["input"]["location"], "Tokyo");
    assert_eq!(result["stop_reason"], "tool_use");
}

#[test]
fn test_openai_to_anthropic_with_content_parts_and_refusal() {
    let input = json!({
        "id": "chatcmpl-123",
        "model": "gpt-4",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": [
                    {"type": "text", "text": "Hello"},
                    {"type": "refusal", "refusal": "I can't do that"}
                ]
            },
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5}
    });

    let result = openai_to_anthropic(input).unwrap();
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(result["content"][0]["text"], "Hello");
    assert_eq!(result["content"][1]["type"], "text");
    assert_eq!(result["content"][1]["text"], "I can't do that");
}

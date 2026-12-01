use super::*;

#[test]
fn responses_request_with_stream_injects_include_usage() {
    let input = json!({
        "model": "kimi-k2.6",
        "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi"}]}],
        "stream": true
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert_eq!(result["stream"], true);
    assert_eq!(result["stream_options"]["include_usage"], true);
}

#[test]
fn responses_request_without_stream_omits_stream_options() {
    let input = json!({
        "model": "kimi-k2.6",
        "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi"}]}]
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert!(result.get("stream_options").is_none());
}

#[test]
fn responses_request_merges_include_usage_into_existing_stream_options() {
    let input = json!({
        "model": "kimi-k2.6",
        "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi"}]}],
        "stream": true,
        "stream_options": {"continuous_usage_stats": true}
    });

    let result = responses_to_chat_completions(input).unwrap();

    // 既补上 include_usage，又保留客户端原有的 stream_options 字段。
    assert_eq!(result["stream_options"]["include_usage"], true);
    assert_eq!(result["stream_options"]["continuous_usage_stats"], true);
}

#[test]
fn responses_request_maps_input_file_content_parts() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [{
            "role": "user",
            "content": [
                {"type": "input_text", "text": "Summarize this."},
                {
                    "type": "input_file",
                    "file_id": "file_123",
                    "file_url": "https://example.com/spec.pdf",
                    "filename": "spec.pdf"
                },
                {
                    "type": "input_audio",
                    "input_audio": {
                        "data": "UklGRg==",
                        "format": "wav"
                    }
                }
            ]
        }]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let content = result["messages"][0]["content"].as_array().unwrap();

    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "file");
    assert_eq!(content[1]["file"]["file_id"], "file_123");
    assert!(content[1]["file"].get("file_url").is_none());
    assert_eq!(content[1]["file"]["filename"], "spec.pdf");
    assert_eq!(content[2]["type"], "input_audio");
    assert_eq!(content[2]["input_audio"]["format"], "wav");
}

#[test]
fn responses_request_does_not_emit_chat_file_for_url_only_input_file() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [{
            "role": "user",
            "content": [
                {"type": "input_text", "text": "Summarize this URL file."},
                {
                    "type": "input_file",
                    "file_url": "https://example.com/spec.pdf"
                }
            ]
        }]
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert_eq!(result["messages"][0]["content"], "Summarize this URL file.");
}

#[test]
fn responses_request_maps_top_level_input_file_item() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "input_file",
                "file_id": "file_top",
                "filename": "top.pdf"
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let content = result["messages"][0]["content"].as_array().unwrap();

    assert_eq!(result["messages"][0]["role"], "user");
    assert_eq!(content[0]["type"], "file");
    assert_eq!(content[0]["file"]["file_id"], "file_top");
    assert_eq!(content[0]["file"]["filename"], "top.pdf");
}

#[test]
fn top_level_user_content_part_clears_pending_reasoning() {
    let input = json!({
        "model": "gpt-5.4",
        "input": [
            {
                "type": "reasoning",
                "summary": [{"text": "stale reasoning"}]
            },
            {
                "type": "input_text",
                "text": "Please run the tool."
            },
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "lookup",
                "arguments": "{}"
            }
        ],
        "tools": [{
            "type": "function",
            "name": "lookup",
            "parameters": {"type": "object"}
        }]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let messages = result["messages"].as_array().unwrap();

    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], "Please run the tool.");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["reasoning_content"], "tool call");
}

#[test]
fn responses_request_to_chat_maps_messages_tools_and_limits() {
    let input = json!({
        "model": "gpt-5.4",
        "instructions": "You are concise.",
        "input": [
            {
                "role": "user",
                "content": [
                    {"type": "input_text", "text": "Weather?"},
                    {"type": "input_image", "image_url": "data:image/png;base64,abc"},
                    {"type": "input_text", "text": "Use Celsius."}
                ]
            },
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "get_weather",
                "arguments": "{\"city\":\"Tokyo\"}"
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "Sunny"
            }
        ],
        "tools": [{
            "type": "function",
            "name": "get_weather",
            "description": "Get weather",
            "parameters": {"type": "object"},
            "strict": true
        }],
        "tool_choice": {"type": "function", "name": "get_weather"},
        "max_output_tokens": 100,
        "reasoning": {"effort": "high"},
        "stream": true
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert_eq!(result["model"], "gpt-5.4");
    assert_eq!(result["messages"][0]["role"], "system");
    assert_eq!(result["messages"][1]["role"], "user");
    assert_eq!(result["messages"][1]["content"][0]["type"], "text");
    assert_eq!(result["messages"][1]["content"][1]["type"], "image_url");
    assert_eq!(result["messages"][1]["content"][2]["type"], "text");
    assert_eq!(result["messages"][1]["content"][2]["text"], "Use Celsius.");
    assert_eq!(result["messages"][2]["tool_calls"][0]["id"], "call_1");
    assert_eq!(result["messages"][3]["role"], "tool");
    assert_eq!(result["tools"][0]["function"]["name"], "get_weather");
    assert_eq!(result["tools"][0]["function"]["strict"], true);
    assert_eq!(result["tool_choice"]["function"]["name"], "get_weather");
    assert_eq!(result["max_tokens"], 100);
    assert_eq!(result["reasoning_effort"], "high");
}

#[test]
fn responses_request_to_chat_exposes_tool_search_and_loaded_namespace_tools() {
    let input = json!({
        "model": "gpt-5.4",
        "tools": [{"type": "tool_search"}],
        "input": [
            {
                "type": "tool_search_call",
                "call_id": "call_tool_search_1",
                "status": "completed",
                "execution": "client",
                "arguments": {"query": "Gmail search emails", "limit": 5}
            },
            {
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
                        "strict": false,
                        "parameters": {
                            "type": "object",
                            "properties": {
                                "query": {"type": "string"},
                                "max_results": {"type": "integer"}
                            },
                            "required": ["query"]
                        }
                    }]
                }]
            },
            {
                "type": "message",
                "role": "user",
                "content": "Search unread inbox mail."
            }
        ]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let tools = result["tools"].as_array().unwrap();
    let tool_names = tools
        .iter()
        .filter_map(|tool| tool.pointer("/function/name").and_then(|v| v.as_str()))
        .collect::<Vec<_>>();

    assert!(tool_names.contains(&"tool_search"));
    assert!(tool_names.contains(&"mcp__codex_apps__gmail___search_emails"));
    assert_eq!(
        result["messages"][0]["tool_calls"][0]["function"]["name"],
        "tool_search"
    );
    assert_eq!(result["messages"][1]["role"], "tool");
    assert_eq!(result["messages"][1]["tool_call_id"], "call_tool_search_1");
    assert!(result["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("mcp__codex_apps__gmail"));
}

#[test]
fn responses_request_to_chat_maps_custom_tool_and_choice() {
    let input = json!({
        "model": "gpt-5.4",
        "tools": [{
            "type": "custom",
            "name": "apply_patch",
            "description": "Apply a patch to files."
        }],
        "tool_choice": {"type": "custom", "name": "apply_patch"},
        "input": [{
            "type": "custom_tool_call",
            "id": "ctc_1",
            "call_id": "call_patch",
            "name": "apply_patch",
            "input": "*** Begin Patch\n*** End Patch"
        }]
    });

    let result = responses_to_chat_completions(input).unwrap();

    assert_eq!(result["tools"][0]["function"]["name"], "apply_patch");
    assert_eq!(
        result["tools"][0]["function"]["parameters"]["required"][0],
        "input"
    );
    assert_eq!(result["tool_choice"]["function"]["name"], "apply_patch");
    assert_eq!(
        result["messages"][0]["tool_calls"][0]["function"]["arguments"],
        r#"{"input":"*** Begin Patch\n*** End Patch"}"#
    );
}

#[test]
fn responses_request_to_chat_preserves_custom_tool_metadata_in_description() {
    let input = json!({
        "model": "gpt-5.4",
        "tools": [{
            "type": "custom",
            "name": "apply_patch",
            "description": "Use the `apply_patch` tool to edit files. This is a FREEFORM tool, so do not wrap the patch in JSON.",
            "format": {
                "type": "grammar",
                "syntax": "lark",
                "definition": "start: begin_patch hunk+ end_patch"
            }
        }]
    });

    let result = responses_to_chat_completions(input).unwrap();
    let description = result["tools"][0]["function"]["description"]
        .as_str()
        .unwrap();

    assert!(description.starts_with("Original tool definition:"));
    assert!(!description.contains("Original Codex tool definition"));
    assert!(description.contains("\"type\":\"custom\""));
    assert!(description.contains("\"format\":"));
    assert!(description.contains("\"syntax\":\"lark\""));
}

#[test]
fn responses_request_to_chat_uses_provider_reasoning_effort_for_deepseek_model() {
    let input = json!({
        "model": "deepseek-v4-pro",
        "input": "hello",
        "reasoning": {"effort": "xhigh"}
    });
    let config = CodexChatReasoningConfig {
        supports_thinking: Some(true),
        supports_effort: Some(true),
        thinking_param: Some("thinking".to_string()),
        effort_param: Some("reasoning_effort".to_string()),
        effort_value_mode: Some("deepseek".to_string()),
        output_format: Some("reasoning_content".to_string()),
    };

    let result = responses_to_chat_completions_with_reasoning(input, Some(&config)).unwrap();

    assert_eq!(result["thinking"]["type"], "enabled");
    assert_eq!(result["reasoning_effort"], "max");
}

#[test]
fn responses_request_to_chat_maps_openrouter_to_native_reasoning_object() {
    // OpenRouter 平台形态：原生 reasoning:{effort} 对象 + "openrouter" 值映射
    // （与 infer_aggregator_platform_config 推断出的配置保持一致）。
    let config = CodexChatReasoningConfig {
        supports_thinking: Some(false),
        supports_effort: Some(true),
        thinking_param: Some("none".to_string()),
        effort_param: Some("reasoning.effort".to_string()),
        effort_value_mode: Some("openrouter".to_string()),
        output_format: Some("auto".to_string()),
    };

    // max 不在 OpenRouter 枚举内（见 openclaw#77350），必须钳成 xhigh，
    // 且写进原生 reasoning 对象，而非顶层 reasoning_effort 别名。
    let input = json!({
        "model": "deepseek/deepseek-chat-v3.1",
        "input": "hello",
        "reasoning": {"effort": "max"}
    });
    let result = responses_to_chat_completions_with_reasoning(input, Some(&config)).unwrap();

    assert_eq!(result["reasoning"]["effort"], "xhigh");
    assert!(result.get("reasoning_effort").is_none());
    // thinking_param=none：即使 supports_effort 把 supports_thinking 带成 true，
    // 也不写任何 thinking 字段（OpenRouter 不认 thinking:{type}）。
    assert!(result.get("thinking").is_none());

    // 合法档位原样透传。
    let input_high = json!({
        "model": "deepseek/deepseek-chat-v3.1",
        "input": "hello",
        "reasoning": {"effort": "high"}
    });
    let result_high =
        responses_to_chat_completions_with_reasoning(input_high, Some(&config)).unwrap();
    assert_eq!(result_high["reasoning"]["effort"], "high");
    assert!(result_high.get("reasoning_effort").is_none());
}

#[test]
fn responses_request_to_chat_passes_explicit_none_through_for_openrouter() {
    // OpenRouter 原生 reasoning 对象支持显式关闭：effort=none 应忠实转发为
    // {"reasoning":{"effort":"none"}}，而非被吞掉——否则默认开思考的模型无法关闭，
    // 带来行为与成本偏差。
    let config = CodexChatReasoningConfig {
        supports_thinking: Some(false),
        supports_effort: Some(true),
        thinking_param: Some("none".to_string()),
        effort_param: Some("reasoning.effort".to_string()),
        effort_value_mode: Some("openrouter".to_string()),
        output_format: Some("auto".to_string()),
    };

    let input = json!({
        "model": "openai/gpt-5",
        "input": "hello",
        "reasoning": {"effort": "none"}
    });
    let result = responses_to_chat_completions_with_reasoning(input, Some(&config)).unwrap();

    assert_eq!(result["reasoning"]["effort"], "none");
    // none 不是 OpenAI 顶层 reasoning_effort 的合法枚举，不写顶层别名；也不写 thinking。
    assert!(result.get("reasoning_effort").is_none());
    assert!(result.get("thinking").is_none());
}

#[test]
fn responses_request_to_chat_drops_explicit_none_for_top_level_effort_provider() {
    // 对照：顶层 reasoning_effort 平台（DeepSeek/OpenAI 风格）的 effort 枚举不含 none，
    // 显式 none 不应透传成 reasoning_effort:"none"（会被上游拒），仅走 thinking 关闭路径。
    // 锁定「none 透传仅限 reasoning.effort 形态」的边界，防止回归。
    let config = CodexChatReasoningConfig {
        supports_thinking: Some(true),
        supports_effort: Some(true),
        thinking_param: Some("thinking".to_string()),
        effort_param: Some("reasoning_effort".to_string()),
        effort_value_mode: Some("deepseek".to_string()),
        output_format: Some("reasoning_content".to_string()),
    };

    let input = json!({
        "model": "deepseek-v4-pro",
        "input": "hello",
        "reasoning": {"effort": "none"}
    });
    let result = responses_to_chat_completions_with_reasoning(input, Some(&config)).unwrap();

    // thinking 关闭信号照发；但不写 reasoning_effort，也不写原生 reasoning 对象。
    assert_eq!(result["thinking"]["type"], "disabled");
    assert!(result.get("reasoning_effort").is_none());
    assert!(result.get("reasoning").is_none());
}

#[test]
fn responses_request_to_chat_maps_thinking_only_provider_without_effort() {
    let input = json!({
        "model": "kimi-k2.6",
        "input": "hello",
        "reasoning": {"effort": "high"}
    });
    let config = CodexChatReasoningConfig {
        supports_thinking: Some(true),
        supports_effort: Some(false),
        thinking_param: Some("thinking".to_string()),
        effort_param: Some("none".to_string()),
        effort_value_mode: None,
        output_format: Some("reasoning_content".to_string()),
    };

    let result = responses_to_chat_completions_with_reasoning(input, Some(&config)).unwrap();

    assert_eq!(result["thinking"]["type"], "enabled");
    assert!(result.get("reasoning_effort").is_none());
}

#[test]
fn responses_request_to_chat_maps_enable_thinking_provider() {
    let input = json!({
        "model": "qwen3-max",
        "input": "hello",
        "reasoning": {"effort": "medium"}
    });
    let config = CodexChatReasoningConfig {
        supports_thinking: Some(true),
        supports_effort: Some(false),
        thinking_param: Some("enable_thinking".to_string()),
        effort_param: Some("none".to_string()),
        effort_value_mode: None,
        output_format: Some("reasoning_content".to_string()),
    };

    let result = responses_to_chat_completions_with_reasoning(input, Some(&config)).unwrap();

    assert_eq!(result["enable_thinking"], true);
    assert!(result.get("reasoning_effort").is_none());
}

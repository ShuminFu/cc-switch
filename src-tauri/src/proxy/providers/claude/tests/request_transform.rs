use super::*;

#[test]
fn test_transform_claude_request_for_api_format_responses() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
        }
    }));
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_responses", None, None)
            .unwrap();

    assert_eq!(transformed["model"], "gpt-5.4");
    assert!(transformed.get("input").is_some());
    assert!(transformed.get("max_output_tokens").is_some());
}

#[test]
fn test_transform_claude_request_openai_chat_streaming_injects_include_usage() {
    let provider = create_provider(json!({
        "env": { "ANTHROPIC_BASE_URL": "https://openrouter.ai/api/v1" }
    }));
    // 流式请求必须注入 stream_options.include_usage，否则 OpenAI 兼容上游不在
    // SSE 末尾吐 usage → 转换出的 Anthropic message_delta 全 0 → 整笔 usage 漏记。
    let body = json!({
        "model": "moonshotai/kimi-k2",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128,
        "stream": true
    });
    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();
    assert_eq!(transformed["stream"], true);
    assert_eq!(transformed["stream_options"]["include_usage"], true);
}

#[test]
fn test_transform_claude_request_openai_chat_non_streaming_omits_stream_options() {
    let provider = create_provider(json!({
        "env": { "ANTHROPIC_BASE_URL": "https://openrouter.ai/api/v1" }
    }));
    // 非流式请求不应注入 stream_options（usage 在非流式响应体里恒有）。
    let body = json!({
        "model": "moonshotai/kimi-k2",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });
    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();
    assert!(transformed.get("stream_options").is_none());
}

#[test]
fn test_transform_claude_request_for_codex_oauth_uses_session_cache_key() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            provider_type: Some("codex_oauth".to_string()),
            ..ProviderMeta::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed = transform_claude_request_for_api_format(
        body,
        &provider,
        "openai_responses",
        Some("session-123"),
        None,
    )
    .unwrap();

    assert_eq!(transformed["prompt_cache_key"], "session-123");
}

#[test]
fn test_transform_claude_request_for_codex_oauth_without_session_omits_cache_key() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            provider_type: Some("codex_oauth".to_string()),
            ..ProviderMeta::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_responses", None, None)
            .unwrap();

    assert!(transformed.get("prompt_cache_key").is_none());
}

#[test]
fn test_transform_claude_request_for_responses_uses_session_cache_key() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.openai.example.com"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            ..ProviderMeta::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed = transform_claude_request_for_api_format(
        body,
        &provider,
        "openai_responses",
        Some("claude-session-123"),
        None,
    )
    .unwrap();

    assert_eq!(transformed["prompt_cache_key"], "claude-session-123");
}

#[test]
fn test_transform_claude_request_for_responses_without_session_omits_cache_key() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.openai.example.com"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            ..ProviderMeta::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_responses", None, None)
            .unwrap();

    assert!(transformed.get("prompt_cache_key").is_none());
}

#[test]
fn test_transform_claude_request_for_codex_oauth_keeps_explicit_cache_key() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            provider_type: Some("codex_oauth".to_string()),
            prompt_cache_key: Some("explicit-cache-key".to_string()),
            ..ProviderMeta::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed = transform_claude_request_for_api_format(
        body,
        &provider,
        "openai_responses",
        Some("session-123"),
        None,
    )
    .unwrap();

    assert_eq!(transformed["prompt_cache_key"], "explicit-cache-key");
}

#[test]
fn test_transform_claude_request_for_api_format_codex_oauth_fast_mode_off() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            codex_fast_mode: Some(false),
            ..ProviderMeta::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 128
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_responses", None, None)
            .unwrap();

    assert_eq!(transformed["store"], json!(false));
    assert!(transformed.get("service_tier").is_none());
    assert_eq!(
        transformed["include"],
        json!(["reasoning.encrypted_content"])
    );
}

#[test]
fn test_transform_claude_request_for_api_format_gemini_native() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://generativelanguage.googleapis.com",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("gemini_native".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "gemini-2.5-pro",
        "system": "You are helpful.",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 64
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "gemini_native", None, None)
            .unwrap();

    assert!(transformed.get("contents").is_some());
    assert_eq!(
        transformed["systemInstruction"]["parts"][0]["text"],
        "You are helpful."
    );
    assert_eq!(transformed["generationConfig"]["maxOutputTokens"], 64);
}

#[test]
fn test_transform_claude_request_for_api_format_openai_chat_skips_prompt_cache_key_by_default() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 64
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();

    assert!(transformed.get("prompt_cache_key").is_none());
}

#[test]
fn test_transform_claude_request_for_api_format_openai_chat_keeps_explicit_prompt_cache_key() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            prompt_cache_key: Some("claude-cache-route".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "messages": [{ "role": "user", "content": "hello" }],
        "max_tokens": 64
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();

    assert_eq!(transformed["prompt_cache_key"], "claude-cache-route");
}

#[test]
fn test_transform_openai_chat_skips_reasoning_content_for_generic_provider() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "gpt-5.4",
        "max_tokens": 64,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "I should call the tool."},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();

    let msg = &transformed["messages"][0];
    assert!(msg.get("tool_calls").is_some());
    assert!(msg.get("reasoning_content").is_none());
}

#[test]
fn test_transform_openai_chat_preserves_reasoning_content_for_kimi_provider() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.moonshot.cn/v1",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "kimi-k2.6",
        "max_tokens": 64,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "I should call the tool."},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();

    let msg = &transformed["messages"][0];
    assert_eq!(msg["reasoning_content"], "I should call the tool.");
    assert!(msg.get("tool_calls").is_some());
}

#[test]
fn test_transform_openai_chat_preserves_reasoning_content_for_deepseek_provider() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.deepseek.com/v1",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "deepseek-v4-flash",
        "max_tokens": 64,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "I should call the tool."},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();

    let msg = &transformed["messages"][0];
    assert_eq!(msg["reasoning_content"], "I should call the tool.");
    assert!(msg.get("tool_calls").is_some());
}

#[test]
fn test_transform_openai_chat_preserves_reasoning_content_for_mimo_provider() {
    let provider = create_provider_with_meta(
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.xiaomimimo.com/v1",
                "ANTHROPIC_API_KEY": "test-key"
            }
        }),
        ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        },
    );
    let body = json!({
        "model": "mimo-v2.5-pro",
        "max_tokens": 64,
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "I should call the tool."},
                {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
            ]
        }]
    });

    let transformed =
        transform_claude_request_for_api_format(body, &provider, "openai_chat", None, None)
            .unwrap();

    let msg = &transformed["messages"][0];
    assert_eq!(msg["reasoning_content"], "I should call the tool.");
    assert!(msg.get("tool_calls").is_some());
}

//! Second half of the `claude.rs` tests (CCS-607).

use super::*;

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

#[test]
fn test_deepseek_anthropic_tool_history_injects_missing_thinking() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "text", "text": "I will inspect the repo."},
                {"type": "tool_use", "id": "call_123", "name": "read_file", "input": {"path": "README.md"}}
            ]
        }]
    });

    let changed =
        normalize_anthropic_tool_thinking_history_for_provider(&mut body, &provider, "anthropic");

    assert!(changed);
    let content = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "thinking");
    assert_eq!(content[0]["thinking"], ANTHROPIC_THINKING_PLACEHOLDER);
    assert_eq!(content[1]["type"], "text");
    assert_eq!(content[2]["type"], "tool_use");
}

#[test]
fn test_anthropic_messages_no_longer_hoists_system_role_messages() {
    // After reverting #3775, role=system messages are left in `messages[]`
    // (DeepSeek's endpoint accepts them natively) and the top-level `system`
    // field is untouched, preserving the request prefix.
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "system": "Existing top-level system.",
        "model": "deepseek-v4-pro",
        "messages": [
            { "role": "system", "content": "Message system one." },
            { "role": "user", "content": "hello" },
            {
                "role": "system",
                "content": [{ "type": "text", "text": "Message system two." }]
            }
        ]
    });

    let changed = normalize_anthropic_messages_for_provider(&mut body, &provider, "anthropic");

    assert!(!changed);
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[2]["role"], "system");
    assert_eq!(body["system"], "Existing top-level system.");
}

#[test]
fn test_anthropic_system_role_messages_skip_non_anthropic_format() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/v1",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "messages": [
            { "role": "system", "content": "Keep in messages." },
            { "role": "user", "content": "hello" }
        ]
    });

    let changed = normalize_anthropic_messages_for_provider(&mut body, &provider, "openai_chat");

    assert!(!changed);
    assert!(body.get("system").is_none());
    assert_eq!(body["messages"][0]["role"], "system");
}

#[test]
fn test_kimi_anthropic_tool_history_injects_missing_thinking() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.kimi.com/coding",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "kimi-for-coding",
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "tool_use", "id": "call_123", "name": "read_file", "input": {"path": "README.md"}}
            ]
        }]
    });

    let changed =
        normalize_anthropic_tool_thinking_history_for_provider(&mut body, &provider, "anthropic");

    assert!(changed);
    let content = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "thinking");
    assert_eq!(content[0]["thinking"], ANTHROPIC_THINKING_PLACEHOLDER);
    assert_eq!(content[1]["type"], "tool_use");
}

#[test]
fn test_deepseek_anthropic_tool_history_rewrites_redacted_thinking() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "tool_use", "id": "call_123", "name": "read_file", "input": {"path": "README.md"}}
            ]
        }]
    });

    let changed =
        normalize_anthropic_tool_thinking_history_for_provider(&mut body, &provider, "anthropic");

    assert!(changed);
    let content = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "thinking");
    assert_eq!(
        content[0]["thinking"],
        ANTHROPIC_REDACTED_THINKING_PLACEHOLDER
    );
    assert!(content[0].get("data").is_none());
}

#[test]
fn test_deepseek_anthropic_tool_history_keeps_thinking_text_but_drops_signature() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "Need to inspect the file.", "signature": "anthropic-signature"},
                {"type": "tool_use", "id": "call_123", "name": "read_file", "input": {"path": "README.md"}}
            ]
        }]
    });

    let changed =
        normalize_anthropic_tool_thinking_history_for_provider(&mut body, &provider, "anthropic");

    assert!(changed);
    let content = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "thinking");
    assert_eq!(content[0]["thinking"], "Need to inspect the file.");
    assert!(content[0].get("signature").is_none());
}

#[test]
fn test_generic_anthropic_tool_history_is_not_modified() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.example.com/anthropic",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "claude-sonnet-4.6",
        "messages": [{
            "role": "assistant",
            "content": [
                {"type": "tool_use", "id": "call_123", "name": "read_file", "input": {"path": "README.md"}}
            ]
        }]
    });
    let original = body.clone();

    let changed =
        normalize_anthropic_tool_thinking_history_for_provider(&mut body, &provider, "anthropic");

    assert!(!changed);
    assert_eq!(body, original);
}

// ==================== normalize_deepseek_thinking_disabled_strip_effort 测试 ====================

fn deepseek_official_provider() -> Provider {
    create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }))
}

#[test]
fn test_deepseek_official_strips_output_config_effort() {
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "output_config": { "effort": "max" },
        "max_tokens": 100000
    });

    let changed =
        normalize_deepseek_thinking_disabled_strip_effort(&mut body, &deepseek_official_provider());

    assert!(changed);
    assert_eq!(body["thinking"]["type"], "disabled");
    assert!(body.get("output_config").is_none());
}

#[test]
fn test_deepseek_official_strips_reasoning_effort() {
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "reasoning_effort": "high",
        "max_tokens": 100000
    });

    let changed =
        normalize_deepseek_thinking_disabled_strip_effort(&mut body, &deepseek_official_provider());

    assert!(changed);
    assert_eq!(body["thinking"]["type"], "disabled");
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn test_deepseek_official_strips_both_effort_fields() {
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "output_config": { "effort": "max" },
        "reasoning_effort": "high",
        "max_tokens": 100000
    });

    let changed =
        normalize_deepseek_thinking_disabled_strip_effort(&mut body, &deepseek_official_provider());

    assert!(changed);
    assert_eq!(body["thinking"]["type"], "disabled");
    assert!(body.get("output_config").is_none());
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn test_deepseek_official_no_effort_no_change() {
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "max_tokens": 100000
    });
    let original = body.clone();

    let changed =
        normalize_deepseek_thinking_disabled_strip_effort(&mut body, &deepseek_official_provider());

    assert!(!changed);
    assert_eq!(body, original);
}

#[test]
fn test_deepseek_official_preserves_output_config_other_fields() {
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "output_config": { "effort": "max", "temperature": 0.5 },
        "max_tokens": 100000
    });

    let changed =
        normalize_deepseek_thinking_disabled_strip_effort(&mut body, &deepseek_official_provider());

    assert!(changed);
    assert_eq!(body["output_config"]["temperature"], 0.5);
    assert!(body["output_config"].get("effort").is_none());
}

#[test]
fn test_deepseek_official_non_disabled_not_modified() {
    let cases = vec![
        (
            "enabled",
            json!({ "type": "enabled", "budget_tokens": 16000 }),
        ),
        ("adaptive", json!({ "type": "adaptive" })),
    ];

    for (label, thinking_value) in cases {
        let mut body = json!({
            "model": "deepseek-v4-pro",
            "thinking": thinking_value,
            "output_config": { "effort": "max" },
            "max_tokens": 100000
        });
        let original = body.clone();

        let changed = normalize_deepseek_thinking_disabled_strip_effort(
            &mut body,
            &deepseek_official_provider(),
        );

        assert!(!changed, "should not modify thinking.type={label}");
        assert_eq!(body, original);
    }

    // missing thinking field entirely
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "output_config": { "effort": "max" },
        "max_tokens": 100000
    });
    let original = body.clone();
    assert!(!normalize_deepseek_thinking_disabled_strip_effort(
        &mut body,
        &deepseek_official_provider()
    ));
    assert_eq!(body, original);
}

#[test]
fn test_deepseek_official_url_with_trailing_slash() {
    let provider = create_provider(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic/",
            "ANTHROPIC_API_KEY": "test-key"
        }
    }));
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "output_config": { "effort": "max" },
        "max_tokens": 100000
    });

    let changed = normalize_deepseek_thinking_disabled_strip_effort(&mut body, &provider);

    assert!(changed);
    assert!(body.get("output_config").is_none());
}

#[test]
fn test_deepseek_official_detected_via_base_url_fallback() {
    let provider = create_provider(json!({
        "base_url": "https://api.deepseek.com/anthropic",
        "ANTHROPIC_API_KEY": "test-key"
    }));
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "reasoning_effort": "high",
        "max_tokens": 100000
    });

    let changed = normalize_deepseek_thinking_disabled_strip_effort(&mut body, &provider);

    assert!(changed);
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn test_non_deepseek_endpoint_not_modified() {
    let providers = vec![
        create_provider(json!({
            "env": { "ANTHROPIC_BASE_URL": "https://other-api.com/anthropic", "ANTHROPIC_API_KEY": "test-key" }
        })),
        create_provider(json!({
            "env": { "ANTHROPIC_BASE_URL": "https://api.anthropic.com", "ANTHROPIC_API_KEY": "test-key" }
        })),
    ];

    for provider in providers {
        let mut body = json!({
            "model": "deepseek-v4-pro",
            "thinking": { "type": "disabled" },
            "output_config": { "effort": "max" },
            "max_tokens": 100000
        });
        let original = body.clone();

        let changed = normalize_deepseek_thinking_disabled_strip_effort(&mut body, &provider);

        assert!(
            !changed,
            "should not modify for {}",
            provider.settings_config["env"]["ANTHROPIC_BASE_URL"]
        );
        assert_eq!(body, original);
    }
}

#[test]
fn test_normalize_messages_pipeline_strips_effort_for_deepseek() {
    let mut body = json!({
        "model": "deepseek-v4-pro",
        "thinking": { "type": "disabled" },
        "output_config": { "effort": "max" },
        "max_tokens": 100000,
        "messages": [{ "role": "user", "content": "hello" }]
    });

    let changed = normalize_anthropic_messages_for_provider(
        &mut body,
        &deepseek_official_provider(),
        "anthropic",
    );

    assert!(changed);
    assert_eq!(body["thinking"]["type"], "disabled");
    assert!(body.get("output_config").is_none());
}

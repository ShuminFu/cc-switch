use super::*;
use serde_json::json;

#[test]
fn test_claude_response_parsing() {
    let response = json!({
        "model": "claude-sonnet-4-20250514",
        "usage": {
            "input_tokens": 100,
            "output_tokens": 50,
            "cache_read_input_tokens": 20,
            "cache_creation_input_tokens": 10
        }
    });

    let usage = TokenUsage::from_claude_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.cache_read_tokens, 20);
    assert_eq!(usage.cache_creation_tokens, 10);
    assert_eq!(usage.model, Some("claude-sonnet-4-20250514".to_string()));
}

#[test]
fn test_has_billable_tokens_gates_empty_usage() {
    // 全 0 usage（如上游省略 usage 时合成的全 0 终止事件）不应计费——
    // 这是 Codex 流式空行多记修复（D）的闸门依据。
    assert!(!TokenUsage::default().has_billable_tokens());
    // 仅有 cache_read 也属于真实计费 token，必须计入。
    let only_cache = TokenUsage {
        cache_read_tokens: 100,
        ..Default::default()
    };
    assert!(only_cache.has_billable_tokens());
    let normal = TokenUsage {
        input_tokens: 10,
        output_tokens: 5,
        ..Default::default()
    };
    assert!(normal.has_billable_tokens());
}

#[test]
fn test_claude_stream_cache_only_request_is_recorded() {
    // P2 回归：完全缓存命中、无输出的流式请求（input==0 && output==0 但 cache_read>0）
    // 是真实计费，必须保留——旧 gate `input>0 || output>0` 会把它丢弃。
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "id": "msg_cacheonly",
                "model": "claude-opus-4-8",
                "usage": {
                    "input_tokens": 0,
                    "cache_read_input_tokens": 50000,
                    "cache_creation_input_tokens": 0
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": { "output_tokens": 0 }
        }),
    ];
    let usage = TokenUsage::from_claude_stream_events(&events)
        .expect("cache-only 流式请求必须被记录，不能被 input/output gate 丢弃");
    assert_eq!(usage.input_tokens, 0);
    assert_eq!(usage.output_tokens, 0);
    assert_eq!(usage.cache_read_tokens, 50000);
    assert_eq!(usage.message_id, Some("msg_cacheonly".to_string()));
}

#[test]
fn test_codex_response_auto_returns_some_for_synthetic_all_zero() {
    // P3 回归：上游非流式 Chat 省略 usage 时转换器合成的全 0 usage，from_codex_response_auto
    // 仍返回 Some（字段存在、无 positivity check）——证明 handlers 必须用 has_billable_tokens
    // 闸门才能挡住空行，单靠 `if let Some` 不够。
    let synthetic = json!({
        "usage": { "input_tokens": 0, "output_tokens": 0, "total_tokens": 0 }
    });
    let usage = TokenUsage::from_codex_response_auto(&synthetic)
        .expect("全 0 usage 字段存在时 from_codex_response_auto 返回 Some");
    assert!(
        !usage.has_billable_tokens(),
        "全 0 usage 必须被 has_billable_tokens 判为非计费，由 handlers 闸门跳过"
    );
}

#[test]
fn test_claude_response_parsing_no_model() {
    let response = json!({
        "usage": {
            "input_tokens": 100,
            "output_tokens": 50,
            "cache_read_input_tokens": 20,
            "cache_creation_input_tokens": 10
        }
    });

    let usage = TokenUsage::from_claude_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.cache_read_tokens, 20);
    assert_eq!(usage.cache_creation_tokens, 10);
    assert_eq!(usage.model, None);
}

#[test]
fn test_claude_stream_parsing() {
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "model": "claude-sonnet-4-20250514",
                "usage": {
                    "input_tokens": 100,
                    "cache_read_input_tokens": 20,
                    "cache_creation_input_tokens": 10
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "output_tokens": 50
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.cache_read_tokens, 20);
    assert_eq!(usage.cache_creation_tokens, 10);
    assert_eq!(usage.model, Some("claude-sonnet-4-20250514".to_string()));
}

#[test]
fn test_claude_stream_parsing_no_model() {
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "usage": {
                    "input_tokens": 100,
                    "cache_read_input_tokens": 20,
                    "cache_creation_input_tokens": 10
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "output_tokens": 50
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.cache_read_tokens, 20);
    assert_eq!(usage.cache_creation_tokens, 10);
    assert_eq!(usage.model, None);
}

#[test]
fn test_openrouter_response_parsing() {
    let response = json!({
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 50
        }
    });

    let usage = TokenUsage::from_openrouter_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.cache_read_tokens, 0);
    assert_eq!(usage.cache_creation_tokens, 0);
}

#[test]
fn test_gemini_response_parsing() {
    let response = json!({
        "modelVersion": "gemini-3-pro-high",
        "usageMetadata": {
            "promptTokenCount": 8383,
            "candidatesTokenCount": 50,
            "thoughtsTokenCount": 114,
            "totalTokenCount": 8547,
            "cachedContentTokenCount": 20
        }
    });

    let usage = TokenUsage::from_gemini_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 8383);
    // output_tokens = totalTokenCount - promptTokenCount = 8547 - 8383 = 164
    assert_eq!(usage.output_tokens, 164);
    assert_eq!(usage.cache_read_tokens, 20);
    assert_eq!(usage.cache_creation_tokens, 0);
    assert_eq!(usage.model, Some("gemini-3-pro-high".to_string()));
}

#[test]
fn test_gemini_response_parsing_no_model() {
    // 测试没有 modelVersion 字段的情况
    let response = json!({
        "usageMetadata": {
            "promptTokenCount": 100,
            "totalTokenCount": 150,
            "cachedContentTokenCount": 20
        }
    });

    let usage = TokenUsage::from_gemini_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 100);
    // output_tokens = totalTokenCount - promptTokenCount = 150 - 100 = 50
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.cache_read_tokens, 20);
    assert_eq!(usage.cache_creation_tokens, 0);
    assert_eq!(usage.model, None);
}

#[test]
fn test_gemini_response_with_thoughts() {
    // 测试包含 thoughtsTokenCount 的实际响应
    // 这是用户报告的真实场景
    let response = json!({
        "candidates": [
            {
                "content": {
                    "parts": [
                        {
                            "text": "",
                            "thoughtSignature": "EvcECvQE..."
                        }
                    ],
                    "role": "model"
                },
                "finishReason": "STOP"
            }
        ],
        "modelVersion": "gemini-3-pro-high",
        "responseId": "yupTafqLDu-PjMcPhrOx4QQ",
        "usageMetadata": {
            "candidatesTokenCount": 50,
            "promptTokenCount": 8383,
            "thoughtsTokenCount": 114,
            "totalTokenCount": 8547
        }
    });

    let usage = TokenUsage::from_gemini_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 8383);
    // output_tokens = totalTokenCount - promptTokenCount
    // = 8547 - 8383 = 164 (包含 candidatesTokenCount 50 + thoughtsTokenCount 114)
    assert_eq!(usage.output_tokens, 164);
    assert_eq!(usage.cache_read_tokens, 0);
    assert_eq!(usage.cache_creation_tokens, 0);
    assert_eq!(usage.model, Some("gemini-3-pro-high".to_string()));
}

#[test]
fn test_codex_response_parsing_cached_tokens_in_details() {
    let response = json!({
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 500,
            "input_tokens_details": {
                "cached_tokens": 300
            }
        }
    });

    let usage = TokenUsage::from_codex_response(&response).unwrap();
    // 非调整模式：input_tokens 保持原值，但应记录缓存命中
    assert_eq!(usage.input_tokens, 1000);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 300);
}

#[test]
fn test_codex_response_parsing_cache_write_tokens_in_details() {
    let response = json!({
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 500,
            "input_tokens_details": {
                "cached_tokens": 300,
                "cache_write_tokens": 200
            }
        }
    });

    let usage = TokenUsage::from_codex_response(&response).unwrap();
    assert_eq!(usage.input_tokens, 1000);
    assert_eq!(usage.cache_read_tokens, 300);
    assert_eq!(usage.cache_creation_tokens, 200);

    let adjusted = TokenUsage::from_codex_response_adjusted(&response).unwrap();
    assert_eq!(adjusted.input_tokens, 500);
    assert_eq!(adjusted.cache_read_tokens, 300);
    assert_eq!(adjusted.cache_creation_tokens, 200);
}

#[test]
fn test_codex_response_adjusted() {
    let response = json!({
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 500,
            "input_tokens_details": {
                "cached_tokens": 300
            }
        }
    });

    let usage = TokenUsage::from_codex_response_adjusted(&response).unwrap();
    // input_tokens 应该被调整: 1000 - 300 = 700
    assert_eq!(usage.input_tokens, 700);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 300);
}

#[test]
fn test_codex_response_adjusted_no_cache() {
    let response = json!({
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 500
        }
    });

    let usage = TokenUsage::from_codex_response_adjusted(&response).unwrap();
    // 没有 cached_tokens，input_tokens 保持不变
    assert_eq!(usage.input_tokens, 1000);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 0);
}

#[test]
fn test_codex_response_adjusted_cache_read_input_tokens() {
    let response = json!({
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 500,
            "cache_read_input_tokens": 200
        }
    });

    let usage = TokenUsage::from_codex_response_adjusted(&response).unwrap();
    assert_eq!(usage.input_tokens, 800);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 200);
}

#[test]
fn test_codex_response_adjusted_saturating_sub() {
    // 测试 cached_tokens > input_tokens 的边界情况
    let response = json!({
        "usage": {
            "input_tokens": 100,
            "output_tokens": 50,
            "input_tokens_details": {
                "cached_tokens": 200
            }
        }
    });

    let usage = TokenUsage::from_codex_response_adjusted(&response).unwrap();
    // saturating_sub 确保不会下溢
    assert_eq!(usage.input_tokens, 0);
    assert_eq!(usage.cache_read_tokens, 200);
}

#[test]
fn test_openrouter_stream_parsing() {
    // 测试 OpenRouter 转换后的流式响应解析
    // OpenRouter 流式响应经过转换后，input_tokens 在 message_delta 中
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "model": "claude-sonnet-4-20250514",
                "usage": {
                    "input_tokens": 0,
                    "output_tokens": 0
                }
            }
        }),
        json!({
            "type": "message_delta",
            "delta": {
                "stop_reason": "end_turn"
            },
            "usage": {
                "input_tokens": 150,
                "output_tokens": 75
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 150);
    assert_eq!(usage.output_tokens, 75);
    assert_eq!(usage.model, Some("claude-sonnet-4-20250514".to_string()));
}

#[test]
fn test_claude_stream_prefers_smaller_delta_input_and_cache_pair() {
    // 部分 Anthropic-compatible provider 会在 message_start 给出包含缓存的总上下文，
    // 再在 message_delta 给出修正后的 fresh input，需要以 delta usage 为准。
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "model": "qwen-max",
                "usage": {
                    "input_tokens": 200_000,
                    "cache_read_input_tokens": 180_000,
                    "cache_creation_input_tokens": 2_000
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "input_tokens": 80_000,
                "output_tokens": 1_000,
                "cache_read_input_tokens": 120_000,
                "cache_creation_input_tokens": 500
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 80_000);
    assert_eq!(usage.output_tokens, 1_000);
    assert_eq!(usage.cache_read_tokens, 120_000);
    assert_eq!(usage.cache_creation_tokens, 500);
    assert_eq!(usage.model, Some("qwen-max".to_string()));
}

#[test]
fn test_claude_stream_updates_cache_pair_from_later_delta_input() {
    // 有些 provider 会多次发送带 input 的 message_delta；一旦采用过 delta input，
    // 后续相同/更小 input 的 delta 应继续更新同一块里的缓存计数。
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "model": "qwen-max",
                "usage": {
                    "input_tokens": 200_000,
                    "cache_read_input_tokens": 180_000,
                    "cache_creation_input_tokens": 2_000
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "input_tokens": 80_000,
                "output_tokens": 100,
                "cache_read_input_tokens": 110_000,
                "cache_creation_input_tokens": 300
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "input_tokens": 80_000,
                "output_tokens": 1_000,
                "cache_read_input_tokens": 120_000,
                "cache_creation_input_tokens": 500
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 80_000);
    assert_eq!(usage.output_tokens, 1_000);
    assert_eq!(usage.cache_read_tokens, 120_000);
    assert_eq!(usage.cache_creation_tokens, 500);
    assert_eq!(usage.model, Some("qwen-max".to_string()));
}

#[test]
fn test_claude_stream_keeps_start_when_delta_input_is_larger() {
    // 正常 Anthropic 语义下，message_start 的 input_tokens 已经可信；
    // 如果 delta input 变大，不应覆盖 start input/cache。
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "usage": {
                    "input_tokens": 100,
                    "cache_read_input_tokens": 20
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "input_tokens": 150,
                "output_tokens": 75,
                "cache_read_input_tokens": 30
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 75);
    assert_eq!(usage.cache_read_tokens, 20);
}

#[test]
fn test_native_claude_stream_parsing() {
    // 测试原生 Claude API 流式响应解析
    // 原生 Claude API 的 input_tokens 在 message_start 中
    let events = vec![
        json!({
            "type": "message_start",
            "message": {
                "model": "claude-sonnet-4-20250514",
                "usage": {
                    "input_tokens": 200,
                    "cache_read_input_tokens": 50
                }
            }
        }),
        json!({
            "type": "message_delta",
            "usage": {
                "output_tokens": 100
            }
        }),
    ];

    let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
    assert_eq!(usage.input_tokens, 200);
    assert_eq!(usage.output_tokens, 100);
    assert_eq!(usage.cache_read_tokens, 50);
    assert_eq!(usage.model, Some("claude-sonnet-4-20250514".to_string()));
}

// ============================================================================
// 智能 Codex 解析测试
// ============================================================================

#[test]
fn test_codex_response_auto_openai_format() {
    // OpenAI 格式 (prompt_tokens/completion_tokens)
    let response = json!({
        "model": "gpt-4o",
        "usage": {
            "prompt_tokens": 1000,
            "completion_tokens": 500,
            "prompt_tokens_details": {
                "cached_tokens": 200
            }
        }
    });

    let usage = TokenUsage::from_codex_response_auto(&response).unwrap();
    assert_eq!(usage.input_tokens, 1000);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 200);
    assert_eq!(usage.model, Some("gpt-4o".to_string()));
}

#[test]
fn test_codex_response_auto_codex_format() {
    // Codex 格式 (input_tokens/output_tokens)
    let response = json!({
        "model": "o3",
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 500,
            "input_tokens_details": {
                "cached_tokens": 300
            }
        }
    });

    let usage = TokenUsage::from_codex_response_auto(&response).unwrap();
    // 记录原始 input_tokens，不调整
    assert_eq!(usage.input_tokens, 1000);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 300);
    assert_eq!(usage.model, Some("o3".to_string()));
}

#[test]
fn test_codex_stream_events_auto_codex_format() {
    // Codex Responses API 流式格式 (response.completed 事件)
    let events = vec![
        json!({
            "type": "response.created",
            "response": {
                "id": "resp_123"
            }
        }),
        json!({
            "type": "response.completed",
            "response": {
                "model": "o3",
                "usage": {
                    "input_tokens": 1000,
                    "output_tokens": 500,
                    "input_tokens_details": {
                        "cached_tokens": 200
                    }
                }
            }
        }),
    ];

    let usage = TokenUsage::from_codex_stream_events_auto(&events).unwrap();
    // 记录原始 input_tokens，不调整
    assert_eq!(usage.input_tokens, 1000);
    assert_eq!(usage.output_tokens, 500);
    assert_eq!(usage.cache_read_tokens, 200);
    assert_eq!(usage.model, Some("o3".to_string()));
}

#[test]
fn test_codex_stream_events_auto_openai_format() {
    // OpenAI Chat Completions 流式格式 (最后一个 chunk 包含 usage)
    let events = vec![
        json!({
            "id": "chatcmpl-123",
            "model": "gpt-4o",
            "choices": [{"delta": {"content": "Hello"}}]
        }),
        json!({
            "id": "chatcmpl-123",
            "model": "gpt-4o",
            "choices": [{"delta": {}}],
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 50
            }
        }),
    ];

    let usage = TokenUsage::from_codex_stream_events_auto(&events).unwrap();
    assert_eq!(usage.input_tokens, 100);
    assert_eq!(usage.output_tokens, 50);
    assert_eq!(usage.model, Some("gpt-4o".to_string()));
}

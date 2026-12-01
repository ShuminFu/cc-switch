//! Codex 两条桥接的新旧路径对照测试（REF-13 PR 3 的 golden parity 要求）。
//!
//! 对每个输入同时运行旧实现（`transform_codex_* / streaming_codex_*::legacy_*`）与
//! 规范化路径（`Responses.decode → canonical → Chat / Anthropic.encode` 及反向），比较
//! **序列化后的字节**（`serde_json` 开启了 `preserve_order`，键顺序也必须一致）。
//! 流式比较逐 chunk 的输出；每条流整体输入一次，再按 1 / 3 / 17 字节切块输入，
//! 并分别在末尾追加一次传输错误。

use super::{
    anthropic_message_to_responses_sse, anthropic_response_to_responses,
    anthropic_stream_to_responses, chat_response_to_responses, chat_stream_to_responses,
    responses_request_to_anthropic, responses_request_to_chat,
};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::providers::streaming_codex_anthropic::{
    legacy_create_responses_sse_stream_from_anthropic_with_context,
    legacy_responses_sse_events_from_anthropic_message,
};
use crate::proxy::providers::streaming_codex_chat::legacy_create_responses_sse_stream_from_chat_with_context;
use crate::proxy::providers::transform_codex_anthropic::{
    encode_anthropic_thinking_block, legacy_anthropic_response_to_responses_with_context,
    legacy_responses_request_to_anthropic,
};
use crate::proxy::providers::transform_codex_chat::{
    build_codex_tool_context_from_request, legacy_chat_completion_to_response_with_context,
    legacy_responses_to_chat_completions_with_reasoning, CodexToolContext,
};
use bytes::Bytes;
use futures::stream::{self, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;

fn outcome(result: Result<Value, ProxyError>) -> String {
    match result {
        Ok(v) => serde_json::to_string(&v).unwrap(),
        Err(e) => format!("error: {e}"),
    }
}

fn reasoning_configs() -> Vec<Option<CodexChatReasoningConfig>> {
    let config = |supports_thinking: Option<bool>,
                  supports_effort: Option<bool>,
                  thinking_param: Option<&str>,
                  effort_param: Option<&str>,
                  effort_value_mode: Option<&str>| {
        Some(CodexChatReasoningConfig {
            supports_thinking,
            supports_effort,
            thinking_param: thinking_param.map(str::to_string),
            effort_param: effort_param.map(str::to_string),
            effort_value_mode: effort_value_mode.map(str::to_string),
            ..Default::default()
        })
    };
    vec![
        None,
        config(None, None, None, None, None),
        config(None, Some(true), None, None, None),
        config(Some(true), None, Some("enable_thinking"), None, None),
        config(
            None,
            Some(true),
            None,
            Some("reasoning.effort"),
            Some("openrouter"),
        ),
        config(
            Some(true),
            Some(true),
            Some("reasoning_split"),
            None,
            Some("deepseek"),
        ),
        config(
            Some(true),
            Some(true),
            Some(" Thinking "),
            None,
            Some("low_high"),
        ),
    ]
}

fn assert_chat_request_parity(label: &str, input: &Value) {
    for config in reasoning_configs() {
        let legacy = outcome(legacy_responses_to_chat_completions_with_reasoning(
            input.clone(),
            config.as_ref(),
        ));
        let canonical = outcome(responses_request_to_chat(input.clone(), config.as_ref()));
        assert_eq!(
            legacy, canonical,
            "Codex→Chat request parity mismatch for {label} (config {config:?})"
        );
    }
}

fn assert_anthropic_request_parity(label: &str, input: &Value) {
    for default_max_tokens in [8192, 1500] {
        let legacy = outcome(legacy_responses_request_to_anthropic(
            input.clone(),
            default_max_tokens,
        ));
        let canonical = outcome(responses_request_to_anthropic(
            input.clone(),
            default_max_tokens,
        ));
        assert_eq!(
            legacy, canonical,
            "Codex→Anthropic request parity mismatch for {label} (default max {default_max_tokens})"
        );
    }
}

fn assert_request_parity(label: &str, input: &Value) {
    assert_chat_request_parity(label, input);
    assert_anthropic_request_parity(label, input);
}

fn golden_inputs(bridge: &str) -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/bridges")
        .join(bridge);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("golden fixture dir")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let fixture: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            (path.display().to_string(), fixture)
        })
        .collect()
}

/// 带全部 Codex 工具形态的请求：函数、namespace（含超长名）、custom（含字符串简写）、
/// tool_search、Chat 形态的 function、托管工具与空名工具，以及 tool_search_output
/// 动态加载的工具
fn tool_request() -> Value {
    json!({
        "model": "gpt-5",
        "tools": [
            {"type": "function", "name": "shell", "description": "Run", "parameters": {"type": "object", "properties": {"cmd": {"type": "string"}}}, "strict": false},
            {"type": "function", "name": "Read", "parameters": null},
            {"type": "function", "name": "untyped", "parameters": {"type": null, "properties": {"a": {}}}},
            {"type": "custom", "name": "apply_patch", "description": "patch", "format": {"type": "grammar", "definition": "x"}},
            "freeform",
            {"type": "tool_search"},
            {"type": "namespace", "name": "mcp__github", "tools": [
                {"type": "function", "name": "create_issue", "parameters": {"type": "object", "properties": {}}},
                {"type": "function", "name": "a_really_long_tool_name_that_overflows_the_sixty_four_character_limit"},
                {"type": "custom", "name": "ignored_custom_child"}
            ]},
            {"type": "namespace", "name": "kids", "children": [{"type": "function", "name": "child"}]},
            {"type": "function", "function": {"name": "chat_style", "description": "d", "parameters": {"type": "array"}, "extra": 1}, "strict": true},
            {"type": "function", "function": "not-an-object"},
            {"type": "function", "function": {"description": "nameless chat style"}},
            {"type": "web_search"},
            {"type": "function", "name": "  "},
            {"type": "function", "name": "shell", "description": "duplicate"}
        ],
        "input": [{"type": "tool_search_output", "call_id": "ts0", "tools": [
            {"type": "function", "name": "loaded_tool", "parameters": {"type": "object", "properties": {"q": {"type": "string"}}}}
        ]}]
    })
}

fn tool_contexts() -> Vec<CodexToolContext> {
    vec![
        CodexToolContext::default(),
        build_codex_tool_context_from_request(&tool_request()),
    ]
}

fn signed_thinking() -> String {
    encode_anthropic_thinking_block(&json!({
        "type": "thinking",
        "thinking": "prior thought",
        "signature": "sig-1"
    }))
    .unwrap()
}

fn redacted_thinking() -> String {
    encode_anthropic_thinking_block(&json!({"type": "redacted_thinking", "data": "opaque"}))
        .unwrap()
}

/// 覆盖每种 Responses 条目、内容块与推理归属分支的完整历史
fn rich_history() -> Vec<Value> {
    vec![
        json!({"type": "message", "role": "developer", "content": "Dev rules  "}),
        json!({"type": "message", "role": "system", "content": [
            {"type": "input_text", "text": " sys "},
            {"type": "text", "text": "plain sys"},
            {"type": "input_text", "text": "   "},
            {"type": "input_image", "image_url": "http://x/i.png"}
        ]}),
        json!({"role": "user", "content": [
            {"type": "input_text", "text": "hello"},
            {"type": "input_text", "text": ""},
            {"type": "input_text", "text": "  "},
            {"type": "input_image", "image_url": "data:image/jpeg;base64,AAA"},
            {"type": "input_image", "image_url": {"url": "https://e/x.png", "detail": "high"}},
            {"type": "input_image", "image_url": "ftp://bad"},
            {"type": "input_image", "image_url": 5},
            {"type": "input_image"},
            {"type": "input_file", "file_id": "f1", "filename": "a.pdf"},
            {"type": "input_file", "file_data": "data:application/pdf;base64,QQ==", "filename": "b.pdf"},
            {"type": "input_file", "file_url": "https://f/x.pdf", "filename": ""},
            {"type": "input_file", "file_data": "data:text/plain;base64,"},
            {"type": "input_audio", "input_audio": {"data": "x", "format": "wav"}},
            {"type": "refusal", "refusal": "no"},
            {"type": "text", "text": "loose text"},
            {"type": "mystery"}
        ]}),
        json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": "think 1"}]}),
        json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Sure "}], "reasoning_content": "msg reasoning"}),
        json!({"type": "reasoning", "summary": "think 2", "encrypted_content": signed_thinking()}),
        json!({"type": "function_call", "call_id": "c1", "name": "shell", "arguments": "{\"cmd\": \"ls\"}", "reasoning_content": "fc reasoning"}),
        json!({"type": "function_call", "call_id": "c2", "name": "create_issue", "namespace": "mcp__github", "arguments": ""}),
        json!({"type": "custom_tool_call", "call_id": "c3", "name": "apply_patch", "input": "*** Begin", "reasoning": {"text": "custom why"}}),
        json!({"type": "tool_search_call", "call_id": "c4", "arguments": {"query": "git"}}),
        json!({"type": "function_call", "id": "c5", "name": "Read", "arguments": "{\"file_path\":\"a\",\"pages\":\"\"}", "reasoning_content": "fc reasoning"}),
        json!({"type": "function_call_output", "call_id": "c1", "output": "{\"b\":1,\"a\":2}"}),
        json!({"type": "function_call_output", "call_id": "c2", "output": [
            {"type": "input_text", "text": "[cc-switch:tool-result-error]"},
            {"type": "input_text", "text": "boom"},
            {"type": "output_text", "text": 7},
            {"type": "input_image", "image_url": "data:image/png;base64,BBB"},
            {"type": "input_image", "image_url": "nope"},
            {"type": "input_file", "file_data": "data:application/pdf;base64,"},
            {"type": "input_file", "file_url": "https://f/y.pdf"},
            {"type": "weird", "x": 1}
        ]}),
        json!({"type": "custom_tool_call_output", "call_id": "c3", "output": "done"}),
        json!({"type": "tool_search_output", "call_id": "c4", "tools": [{"type": "function", "name": "loaded_tool"}]}),
        json!({"type": "function_call_output", "call_id": "c5", "output": {"z": [1, {"y": 2, "x": 1}]}}),
        json!({"type": "message", "role": "user", "content": "next"}),
        json!({"type": "reasoning", "content": "orphan before user"}),
        json!({"role": "user", "content": [{"type": "input_text", "text": "again"}]}),
        json!({"type": "reasoning", "encrypted_content": redacted_thinking(), "summary": []}),
        json!({"type": "reasoning", "encrypted_content": "ccswitch-anthropic-thinking-v1:!!!"}),
        json!({"type": "reasoning", "encrypted_content": "other-provider-blob", "text": "kept as text"}),
        json!({"type": "message", "role": "assistant", "content": "answer\n\n"}),
        json!({"type": "function_call", "call_id": "c6", "name": "shell", "arguments": "{}", "status": "incomplete"}),
        json!({"type": "function_call", "call_id": "c7", "name": "shell", "arguments": {"cmd": "pwd"}}),
        json!({"type": "function_call_output", "call_id": "c7", "output": null}),
        json!({"type": "function_call_output", "call_id": "c7"}),
        json!({"type": "reasoning", "summary": [{"text": "trailing a"}, "trailing b", {"content": "trailing c"}]}),
    ]
}

fn request_corpus() -> Vec<Value> {
    let mut corpus = vec![
        json!({}),
        json!({"model": 42, "input": "hi", "instructions": ["a", {"text": "b"}, {"x": 1}, "", {"text": 3}]}),
        json!({"model": "gpt-4o", "input": "", "instructions": "  "}),
        json!({"model": "gpt-4o", "input": "   ", "instructions": 7}),
        json!({"model": "gpt-4o", "input": {"type": "message", "role": "user", "content": "single object"}}),
        json!({"model": "gpt-4o", "input": 12, "instructions": "Be brief."}),
        json!({"model": "gpt-4o", "input": []}),
        json!({"model": "gpt-4o", "input": [{"type": "reasoning", "summary": "only reasoning"}]}),
        // 推理归属：前向附挂、跨 user 边界回溯、去重、空白
        json!({"model": "kimi-k2", "input": [
            {"type": "reasoning", "summary": "r1"},
            {"type": "function_call", "call_id": "a", "name": "shell", "arguments": "{}", "reasoning_content": "r1"},
            {"type": "function_call", "call_id": "b", "name": "shell", "arguments": "{}", "reasoning_content": "  "},
            {"type": "function_call_output", "call_id": "a", "output": "ok"},
            {"type": "function_call_output", "call_id": "b", "output": "ok"},
            {"type": "reasoning", "summary": "r2"},
            {"type": "message", "role": "assistant", "content": "done"},
            {"type": "reasoning", "summary": "r3"},
            {"type": "input_text", "text": "bare user text"},
            {"type": "input_text", "text": "bare assistant text", "role": "assistant", "reasoning_content": "ignored"},
            {"type": "reasoning", "summary": "r4"},
            {"type": "input_image", "image_url": "https://img/x.png", "role": "developer"},
            {"type": "input_file", "file_id": "f9", "role": "user", "content": "file item content"},
            {"type": "input_audio", "input_audio": {"data": "a"}, "role": "assistant"},
            {},
            {"role": "assistant"},
            {"role": "tool", "content": "tool role message"},
            {"role": "latest_reminder", "content": [{"type": "input_text", "text": "remember"}]},
            {"type": "message", "role": "assistant", "content": null, "reasoning": {"summary": "obj reasoning"}},
            {"type": "item_reference", "id": "ref_1"},
            {"type": "web_search_call", "role": "assistant", "content": [{"type": "output_text", "text": "searched"}]},
            {"type": "function_call", "call_id": 9, "id": "fallback_id", "name": "shell", "arguments": "{}"},
            {"type": "custom_tool_call", "id": "ct", "name": "apply_patch"},
            {"type": "tool_search_call", "call_id": "ts", "arguments": "not an object"},
            {"type": "tool_search_call", "call_id": "ts2"},
            {"type": "function_call", "call_id": "x", "name": "shell", "arguments": "{}", "reasoning_details": [{"text": "detail a"}, {"parts": [{"text": "detail b"}]}]}
        ]}),
        // 函数参数解析失败 / 非对象（Anthropic 侧报错）
        json!({"model": "claude-sonnet-4-5", "input": [
            {"role": "user", "content": "x"},
            {"type": "function_call", "call_id": "a", "name": "shell", "arguments": "{bad"}
        ]}),
        json!({"model": "claude-sonnet-4-5", "input": [
            {"role": "user", "content": "x"},
            {"type": "function_call", "call_id": "a", "name": "fs__Read", "namespace": "fs", "arguments": "[1]"}
        ]}),
        // 未配对的工具调用 / 结果、重复 id、空 id
        json!({"model": "claude-sonnet-4-5", "input": [
            {"type": "function_call", "call_id": "lead", "name": "shell", "arguments": "{}"},
            {"role": "user", "content": "after orphan call"},
            {"type": "function_call_output", "call_id": "nobody", "output": "x"},
            {"role": "assistant", "content": "a"},
            {"type": "function_call", "call_id": "d", "name": "shell", "arguments": "{}"},
            {"type": "function_call", "call_id": "d", "name": "shell", "arguments": "{}"},
            {"type": "function_call_output", "call_id": "d", "output": "x"},
            {"type": "function_call", "call_id": "", "name": "shell", "arguments": "{}"},
            {"type": "function_call_output", "call_id": "", "output": "x"},
            {"role": "user", "content": [{"type": "input_text", "text": "tail"}]},
            {"type": "function_call_output", "call_id": "late", "output": "after text"}
        ]}),
        // 只有空白 → 空消息报错
        json!({"model": "claude-sonnet-4-5", "input": [{"role": "user", "content": "  "}, {"role": "assistant", "content": [{"type": "output_text", "text": " "}]}]}),
        json!({"model": "claude-sonnet-4-5", "input": [{"role": "assistant", "content": "   \n"}]}),
    ];

    let mut history = tool_request();
    history["input"] = json!(rich_history());
    history["instructions"] = json!("Follow the rules. ");
    corpus.push(history.clone());

    // 顶层参数组合：模型 × 推理 × tool_choice × 采样 / token 上限 / 透传字段
    let models = [
        json!("gpt-5"),
        json!("o3-mini"),
        json!("claude-sonnet-4-5"),
        json!("claude-opus-4-7"),
        json!("claude-sonnet-5"),
        json!("claude-fable-5"),
    ];
    let reasonings = [
        None,
        Some(json!({"effort": "high"})),
        Some(json!({"effort": "xhigh", "summary": "auto"})),
        Some(json!({"effort": "minimal"})),
        Some(json!({"effort": "none"})),
        Some(json!({"effort": "Disabled"})),
        Some(json!({"effort": "bogus"})),
        Some(json!({"effort": 5})),
        Some(json!(null)),
        Some(json!({})),
    ];
    let tool_choices = [
        None,
        Some(json!("required")),
        Some(json!("auto")),
        Some(json!("none")),
        Some(json!("bogus")),
        Some(json!({"type": "function", "name": "shell"})),
        Some(json!({"type": "function", "name": "create_issue", "namespace": "mcp__github"})),
        Some(json!({"type": "custom", "name": "apply_patch"})),
        Some(json!({"type": "custom"})),
        Some(json!({"type": "tool_search"})),
        Some(json!({"type": "allowed_tools", "tools": []})),
        Some(json!(5)),
    ];
    for (mi, model) in models.iter().enumerate() {
        for (ri, reasoning) in reasonings.iter().enumerate() {
            let mut request = history.clone();
            request["model"] = model.clone();
            if let Some(reasoning) = reasoning {
                request["reasoning"] = reasoning.clone();
            }
            let choice = &tool_choices[(mi * reasonings.len() + ri) % tool_choices.len()];
            if let Some(choice) = choice {
                request["tool_choice"] = choice.clone();
            }
            match (mi + ri) % 5 {
                0 => {
                    request["max_output_tokens"] = json!(1500);
                    request["temperature"] = json!(0.2);
                    request["top_p"] = json!(0.9);
                    request["parallel_tool_calls"] = json!(false);
                }
                1 => {
                    request["max_output_tokens"] = json!(0);
                    request["max_tokens"] = json!(10);
                    request["max_completion_tokens"] = json!(20);
                    request["stream"] = json!(true);
                    request["parallel_tool_calls"] = json!(true);
                }
                2 => {
                    request["max_output_tokens"] = json!("big");
                    request["seed"] = json!(1);
                    request["user"] = json!("u");
                    request["stop"] = json!(["END"]);
                    request["metadata"] = json!({"k": "v"});
                    request["stream_options"] = json!({"include_usage": false});
                    request["service_tier"] = json!("flex");
                }
                3 => {
                    request["max_output_tokens"] = json!(100000);
                    request["temperature"] = json!("hot");
                    request["response_format"] = json!({"type": "json_object"});
                    request["logit_bias"] = json!({"1": 2});
                }
                _ => {
                    request["max_output_tokens"] = json!(4000);
                    request["n"] = json!(2);
                    request["frequency_penalty"] = json!(0.1);
                    request["presence_penalty"] = json!(0.1);
                    request["logprobs"] = json!(true);
                    request["top_logprobs"] = json!(2);
                }
            }
            corpus.push(request);
        }
    }

    // 每种 tool_choice 都和 / 不和工具一起出现；以及只有托管工具的请求
    for choice in tool_choices.iter().flatten() {
        let mut with_tools = tool_request();
        with_tools["model"] = json!("claude-sonnet-4-5");
        with_tools["input"] = json!([{"role": "user", "content": "go"}]);
        with_tools["tool_choice"] = choice.clone();
        with_tools["reasoning"] = json!({"effort": "medium"});
        corpus.push(with_tools);
        corpus.push(json!({
            "model": "claude-sonnet-4-5",
            "input": "go",
            "tools": [{"type": "web_search"}],
            "tool_choice": choice,
            "parallel_tool_calls": false
        }));
    }

    // thinking 历史校验：签名 thinking 与工具调用同轮 / 不同轮
    for (model, reasoning) in [
        ("claude-sonnet-4-5", json!({"effort": "high"})),
        ("claude-opus-4-7", json!({"effort": "low"})),
        ("claude-sonnet-5", json!({"effort": "none"})),
        ("claude-fable-5", json!({"effort": "none"})),
        ("claude-fable-5", json!({"effort": "max"})),
    ] {
        for signed in [true, false] {
            let mut input = vec![
                json!({"role": "user", "content": "q"}),
                json!({"type": "message", "role": "assistant", "content": "let me check"}),
            ];
            if signed {
                input.push(json!({"type": "reasoning", "encrypted_content": signed_thinking()}));
            }
            input.push(json!({"type": "function_call", "call_id": "t1", "name": "shell", "arguments": "{}"}));
            input.push(json!({"type": "function_call_output", "call_id": "t1", "output": "ok"}));
            corpus.push(json!({
                "model": model,
                "reasoning": reasoning,
                "max_output_tokens": 30000,
                "tools": [{"type": "function", "name": "shell"}],
                "tool_choice": "required",
                "input": input
            }));
        }
    }
    corpus
}

#[test]
fn golden_codex_request_fixtures_match_legacy() {
    let chat = golden_inputs("responses_to_chat_completions");
    let anthropic = golden_inputs("responses_request_to_anthropic");
    assert!(
        chat.len() >= 3 && anthropic.len() >= 4,
        "INFRA-09 Codex request fixtures missing"
    );
    // 每份 Responses 请求两条桥接都跑一遍；anthropic_to_responses 的期望输出也是
    // Responses 请求，一并当作语料
    for (label, fixture) in chat.iter().chain(anthropic.iter()) {
        assert_request_parity(label, &fixture["input"]);
    }
    for (label, fixture) in golden_inputs("anthropic_to_responses") {
        assert_request_parity(&label, &fixture["expected"]);
    }
}

#[test]
fn request_corpus_matches_legacy() {
    let corpus = request_corpus();
    assert!(corpus.len() > 100);
    for (i, input) in corpus.iter().enumerate() {
        assert_request_parity(&format!("corpus #{i}"), input);
    }
}

// ---------------------------------------------------------------------------
// 非流式响应
// ---------------------------------------------------------------------------

fn chat_response_corpus() -> Vec<Value> {
    vec![
        json!({}),
        json!({"choices": []}),
        json!({"choices": [{"finish_reason": "stop"}]}),
        json!({"id": "chatcmpl-1", "created": 1700000000, "model": "gpt-4o", "choices": [{"message": {"role": "assistant", "content": "Hello"}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
        json!({"id": "", "model": 5, "created": "x", "choices": [{"message": {"content": "<think>\nplan\n</think>\n\nanswer"}, "finish_reason": "length"}], "usage": null}),
        json!({"id": "resp_kept", "choices": [{"message": {"content": "<think>only open"}, "finish_reason": "content_filter"}], "usage": "bad"}),
        json!({"choices": [{"message": {"content": "  <think></think>after", "reasoning_content": "field wins"}, "finish_reason": "mystery"}]}),
        json!({"choices": [{"message": {"content": [
            {"type": "text", "text": "a"},
            {"type": "output_text", "text": ""},
            {"type": "refusal", "refusal": "nope"},
            {"type": "image_url"},
            {"type": "output_text", "text": "b"}
        ], "refusal": "top refusal", "reasoning": {"text": "obj reasoning"}}}],
          "usage": {"input_tokens": 3, "output_tokens": 4, "total_tokens": 99, "input_tokens_details": {"cached_tokens": 1, "cache_write_tokens": 2}, "completion_tokens_details": {"accepted_prediction_tokens": 1}, "cache_read_input_tokens": null}}),
        json!({"id": "c2", "model": "kimi", "choices": [{"message": {"content": null, "reasoning_content": "  think  ", "tool_calls": [
            {"id": "call_a", "type": "function", "function": {"name": "shell", "arguments": "{\"b\":1,\"a\":2}"}},
            {"function": {"name": "", "arguments": "{}"}},
            {"id": "", "function": {"name": "create_issue", "arguments": ""}},
            {"function": {"name": "mcp__github__create_issue", "arguments": "{}"}},
            {"id": "ctc", "function": {"name": "apply_patch", "arguments": "{\"input\":\"*** Begin\"}"}},
            {"id": "fr", "function": {"name": "freeform", "arguments": "raw text"}},
            {"id": "ts", "function": {"name": "tool_search", "arguments": "{\"query\":\"git\"}"}},
            {"id": "ts2", "function": {"name": "tool_search", "arguments": "plain"}},
            {"id": "ld", "function": {"name": "loaded_tool", "arguments": {"q": "obj"}}}
        ]}, "finish_reason": "tool_calls"}],
          "usage": {"prompt_tokens": 100, "completion_tokens": 20, "prompt_tokens_details": {"cached_tokens": 40, "cache_write_tokens": 5}, "completion_tokens_details": {"reasoning_tokens": 7}, "cache_read_input_tokens": 40, "cache_creation_input_tokens": 9}}),
        json!({"choices": [{"message": {"function_call": {"name": "shell", "arguments": "{}"}}, "finish_reason": "function_call"}], "usage": {"prompt_tokens": 1, "cache_creation_input_tokens": 3}}),
        json!({"choices": [{"message": {"function_call": {"id": "fc9", "name": "", "arguments": "{}"}, "content": ""}}]}),
        json!({"choices": [{"message": {"tool_calls": [], "function_call": {"name": "shell"}}}]}),
    ]
}

fn anthropic_response_corpus() -> Vec<Value> {
    vec![
        json!({}),
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "busy"}}),
        json!({"error": "plain string error"}),
        json!({"error": {"message": 5}}),
        json!({"id": "msg_1", "model": "claude", "content": [{"type": "text", "text": "Hi"}], "stop_reason": "end_turn", "usage": {"input_tokens": 5, "output_tokens": 2}}),
        json!({"id": "resp_x", "model": "claude", "content": [
            {"type": "thinking", "thinking": "plan", "signature": "sig"},
            {"type": "thinking", "thinking": "unsigned"},
            {"type": "text", "text": "a"},
            {"type": "text", "text": ""},
            {"type": "text"},
            {"type": "redacted_thinking", "data": "enc"},
            {"type": "redacted_thinking", "data": ""},
            {"type": "text", "text": "b"},
            {"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {"file_path": "x", "pages": ""}},
            {"type": "tool_use", "id": "toolu_2", "name": "apply_patch", "input": {"input": "*** Begin"}},
            {"type": "tool_use", "id": "toolu_3", "name": "mcp__github__create_issue", "input": {"b": 1, "a": 2}},
            {"type": "tool_use", "id": "toolu_4", "name": "tool_search"},
            {"type": "server_tool_use", "id": "srv", "name": "web_search"},
            {"type": "text", "text": "tail"}
        ], "stop_reason": "tool_use", "usage": {"input_tokens": 10, "output_tokens": 3, "cache_read_input_tokens": 4, "cache_creation_input_tokens": 2, "output_tokens_details": {"thinking_tokens": 1}}}),
        json!({"id": "", "content": [{"type": "text", "text": "cut"}], "stop_reason": "max_tokens", "usage": "x"}),
        json!({"content": "not-array", "stop_reason": "refusal"}),
        json!({"content": [], "stop_reason": "pause_turn", "usage": {"input_tokens": "x", "output_tokens": 1}}),
        json!({"content": [], "stop_reason": "model_context_window_exceeded"}),
    ]
}

#[test]
fn golden_codex_response_fixtures_match_legacy() {
    let chat = golden_inputs("chat_completion_to_response");
    let anthropic = golden_inputs("anthropic_response_to_responses");
    assert!(
        chat.len() >= 4 && anthropic.len() >= 2,
        "INFRA-09 Codex response fixtures missing"
    );
    for context in tool_contexts() {
        for (label, fixture) in &chat {
            assert_chat_response_parity(label, &fixture["input"], &context);
        }
        for (label, fixture) in &anthropic {
            assert_anthropic_response_parity(label, &fixture["input"], &context);
        }
    }
}

fn assert_chat_response_parity(label: &str, input: &Value, context: &CodexToolContext) {
    let legacy = outcome(legacy_chat_completion_to_response_with_context(
        input.clone(),
        context,
    ));
    let canonical = outcome(chat_response_to_responses(input.clone(), context));
    assert_eq!(
        legacy, canonical,
        "Chat→Responses parity mismatch for {label}"
    );
}

fn assert_anthropic_response_parity(label: &str, input: &Value, context: &CodexToolContext) {
    let legacy = outcome(legacy_anthropic_response_to_responses_with_context(
        input.clone(),
        context,
    ));
    let canonical = outcome(anthropic_response_to_responses(input.clone(), context));
    assert_eq!(
        legacy, canonical,
        "Anthropic→Responses parity mismatch for {label}"
    );
    // 上游无视 stream:true 返回整份 JSON 时的 SSE 重放
    let legacy = legacy_responses_sse_events_from_anthropic_message(input, context.clone());
    let canonical = anthropic_message_to_responses_sse(input, context.clone());
    assert_eq!(
        legacy, canonical,
        "Anthropic message→Responses SSE parity mismatch for {label}"
    );
}

#[test]
fn response_corpus_matches_legacy() {
    for context in tool_contexts() {
        for (i, input) in chat_response_corpus().iter().enumerate() {
            assert_chat_response_parity(&format!("chat response #{i}"), input, &context);
        }
        for (i, input) in anthropic_response_corpus().iter().enumerate() {
            assert_anthropic_response_parity(&format!("anthropic response #{i}"), input, &context);
        }
    }
}

// ---------------------------------------------------------------------------
// 流
// ---------------------------------------------------------------------------

type Chunks = Vec<Result<Bytes, std::io::Error>>;

fn chunked(input: &str, size: usize, error_at_end: bool) -> Chunks {
    let mut chunks: Chunks = input
        .as_bytes()
        .chunks(size.max(1))
        .map(|c| Ok(Bytes::from(c.to_vec())))
        .collect();
    if error_at_end {
        chunks.push(Err(std::io::Error::other("connection reset")));
        chunks.push(Ok(Bytes::from_static(b"data: [DONE]\n\n")));
    }
    chunks
}

async fn collect(
    chunks: impl futures::Stream<Item = Result<Bytes, std::io::Error>>,
) -> Vec<String> {
    chunks
        .map(|c| String::from_utf8(c.unwrap().to_vec()).unwrap())
        .collect()
        .await
}

fn chat_stream_corpus() -> Vec<&'static str> {
    vec![
        // 文本 + 末尾 usage + [DONE]
        concat!(
            "data: {\"id\":\"c1\",\"created\":17,\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"Hé\u{4f60}\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"id\":\"c1\",\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":7,\"prompt_tokens_details\":{\"cached_tokens\":20},\"completion_tokens_details\":{\"reasoning_tokens\":2}}}\n\n",
            "data: [DONE]\n\n"
        ),
        // 推理 → 工具（推理归属）→ 迟到的推理；并行工具、参数先于 id/name 到达
        concat!(
            "event: ignored\r\ndata: {\"id\":\"c2\",\"model\":\"deepseek\",\"usage\":{\"prompt_tokens\":9},\"choices\":[{\"delta\":{\"reasoning_content\":\"  \"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"think \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"more\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"{\\\"a\\\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"function\":{\"name\":\"shell\",\"arguments\":\"{\\\"cmd\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\" late\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"ls\\\"}\"}},{\"index\":1,\"id\":\"call_1\",\"function\":{\"name\":\"apply_patch\",\"arguments\":\":1}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":2,\"function\":{\"name\":\"tool_search\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":3,\"id\":\"orphan\"}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0b\",\"function\":{\"name\":\"freeform\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"after tools\"},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":4,\"cache_read_input_tokens\":3}}\n\n",
            "data: [DONE]\n\n"
        ),
        // <think> 前缀拆分（跨 chunk）
        concat!(
            "data: {\"id\":\"c3\",\"model\":\"minimax\",\"choices\":[{\"delta\":{\"content\":\" <thi\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"nk>plan\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\" more</think>\\n\\nAnswer\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\" tail\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        ),
        // 未闭合的 <think> 在工具调用边界与结束时冲刷
        concat!(
            "data: {\"id\":\"c4\",\"choices\":[{\"delta\":{\"content\":\"<think>never closed\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"t\",\"function\":{\"name\":\"mcp__github__create_issue\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"<think>after</think>x\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"reopened\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n"
        ),
        concat!(
            "data: {\"id\":\"c5\",\"choices\":[{\"delta\":{\"content\":\"<thi\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n"
        ),
        concat!(
            "data: {\"id\":\"c5b\",\"choices\":[{\"delta\":{\"content\":\"<think>open only\"}}]}\n\n",
            "data: [DONE]\n\n"
        ),
        // 上游错误事件（之后的内容不再处理）
        concat!(
            "data: {\"id\":\"c6\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "event: error\ndata: {\"error\":{\"message\":\"rate limited\",\"code\":\"429\"}}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"ignored\"}}]}\n\n"
        ),
        "data: {\"error\":\"plain\"}\n\n",
        "data: {\"error\":{\"detail\":\"d\",\"type\":\"\"}}\n\n",
        // [DONE] 之后还有内容 / 错误
        concat!(
            "data: {\"id\":\"c7\",\"choices\":[{\"delta\":{\"content\":\"a\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
            "data: {\"id\":\"c7b\",\"model\":\"m2\",\"choices\":[{\"delta\":{\"content\":\"b\",\"reasoning\":\"r\"}}]}\n\n",
            "data: [DONE]\n\n",
            "data: {\"error\":{\"message\":\"after done\"}}\n\n"
        ),
        // 截断：有输出 → length；无输出 → failed
        concat!(
            "data: {\"id\":\"c8\",\"choices\":[{\"delta\":{\"content\":\"trunc\"}}]}\n\n",
            "data: {\"id\":\"c8\",\"choices\":[{\"delta\":{\"content\":\"ated\"}}]}"
        ),
        "data: {\"id\":\"c9\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{}\"}}]}}]}\n\n",
        "data: {\"id\":\"c10\",\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
        // 注释、非法 JSON、多 data 行
        concat!(
            ": keep-alive\n\n",
            "data: not json\n\n",
            "data: {\"id\":\"c11\",\"choices\":[{\"delta\":{\"content\":\"multi\"}}]}\n",
            "data: {\"ignored\":true}\n\n",
            "data: {\"id\":\"c11\",\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data:[DONE]\n\n"
        ),
        // custom 工具的参数增量不外发
        concat!(
            "data: {\"id\":\"c12\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"p\",\"function\":{\"name\":\"apply_patch\",\"arguments\":\"{\\\"input\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"*** Begin\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"q\",\"function\":{\"name\":\"freeform\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n"
        ),
        // 工具先于任何推理开始，之后的推理（带前导空白）归属到活跃工具
        concat!(
            "data: {\"id\":\"c13\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"  why \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"because\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"w\",\"function\":{\"name\":\"shell\",\"arguments\":\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        ),
        "data: [DONE]\n\n",
        "",
    ]
}

fn anthropic_stream_corpus() -> Vec<String> {
    let signed = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"model\":\"claude\",\"usage\":{\"input_tokens\":10,\"output_tokens\":1,\"cache_read_input_tokens\":null}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"plan\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"pre\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hé\u{4f60}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"Read\",\"input\":{}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"file_path\\\":\\\"a\\\",\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"pages\\\":\\\"\\\"}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":3,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_2\",\"name\":\"apply_patch\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"input\\\":\\\"*** Begin\\\"}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":3}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":4,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_3\",\"name\":\"mcp__github__create_issue\",\"input\":{\"b\":1,\"a\":2}}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":4}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":5,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"enc\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":5}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":30,\"cache_creation_input_tokens\":4}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    vec![
        signed.to_string(),
        // 未签名 thinking、交叉类型的增量、重复开始同一索引、未知块、ping
        concat!(
            "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"start \"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"cross\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":5}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"after stop\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{}\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"thinking_delta\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"replaced\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"server_tool_use\",\"id\":\"s\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":9,\"delta\":{\"type\":\"text_delta\",\"text\":\"nowhere\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"no index\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        )
        .to_string(),
        // message_delta 之后直接断开（缺 message_stop），最后一个事件缺空行
        concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"resp_2\",\"model\":\"\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"},\"usage\":{\"output_tokens\":2}}"
        )
        .to_string(),
        // 中途截断：有输出（工具调用）→ incomplete
        concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_3\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_9\",\"name\":\"shell\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"cmd\\\":\"}}\n\n"
        )
        .to_string(),
        concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_3b\",\"model\":\"claude\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_c\",\"name\":\"apply_patch\"}}\n\n"
        )
        .to_string(),
        // 无输出就结束 → failed
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_4\"}}\n\n".to_string(),
        "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":5}}\n\n".to_string(),
        // 上游错误事件
        concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_5\"}}\n\n",
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"busy\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\"}}\n\n"
        )
        .to_string(),
        "event: error\ndata: {\"error\":\"plain\"}\n\n".to_string(),
        concat!(
            "data: {\"type\":\"message_stop\"}\n\n",
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"after stop\"}}\n\n"
        )
        .to_string(),
        // 上游无视 stream:true 直接返回 JSON（含空行的格式化 JSON）
        "{\n  \"id\": \"msg_json\",\n\n  \"model\": \"claude\",\n  \"content\": [{\"type\": \"text\", \"text\": \"whole\"}, {\"type\": \"tool_use\", \"id\": \"t\", \"name\": \"shell\", \"input\": {\"cmd\": \"ls\"}}, {\"type\": \"thinking\", \"thinking\": \"t\", \"signature\": \"s\"}],\n  \"stop_reason\": \"tool_use\",\n  \"usage\": {\"input_tokens\": 3, \"output_tokens\": 4}\n}".to_string(),
        "\u{feff} {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"bad\"}}".to_string(),
        "{\"broken json".to_string(),
        // 先来一个 message_delta（未开始）再给 JSON：旧实现用全新状态转换
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"input_tokens\":99}}\n\n{\"id\":\"msg_after\",\"content\":[{\"type\":\"text\",\"text\":\"x\"}]}".to_string(),
        "data: {\"type\":\"message_delta\",\"usage\":{\"input_tokens\":7}}\n\n{\"id\":\"msg_after2\",\"content\":[{\"type\":\"text\",\"text\":\"y\"}],\"usage\":{\"output_tokens\":1}}".to_string(),
        // 没有 message_start 的流
        concat!(
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"bare\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n"
        )
        .to_string(),
        String::new(),
        "   \n".to_string(),
    ]
}

#[tokio::test]
async fn chat_stream_corpus_matches_legacy() {
    for context in tool_contexts() {
        for (i, input) in chat_stream_corpus().into_iter().enumerate() {
            for size in [usize::MAX, 1, 3, 17] {
                for error_at_end in [false, true] {
                    let legacy =
                        collect(legacy_create_responses_sse_stream_from_chat_with_context(
                            stream::iter(chunked(input, size, error_at_end)),
                            context.clone(),
                        ))
                        .await;
                    let canonical = collect(chat_stream_to_responses(
                        stream::iter(chunked(input, size, error_at_end)),
                        context.clone(),
                    ))
                    .await;
                    assert_eq!(
                        legacy, canonical,
                        "Chat→Responses stream parity mismatch for corpus #{i} (chunk size {size}, error_at_end={error_at_end})"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn anthropic_stream_corpus_matches_legacy() {
    for context in tool_contexts() {
        for (i, input) in anthropic_stream_corpus().iter().enumerate() {
            for size in [usize::MAX, 1, 3, 17] {
                for error_at_end in [false, true] {
                    let legacy = collect(
                        legacy_create_responses_sse_stream_from_anthropic_with_context(
                            stream::iter(chunked(input, size, error_at_end)),
                            context.clone(),
                        ),
                    )
                    .await;
                    let canonical = collect(anthropic_stream_to_responses(
                        stream::iter(chunked(input, size, error_at_end)),
                        context.clone(),
                    ))
                    .await;
                    assert_eq!(
                        legacy, canonical,
                        "Anthropic→Responses stream parity mismatch for corpus #{i} (chunk size {size}, error_at_end={error_at_end})"
                    );
                }
            }
        }
    }
}

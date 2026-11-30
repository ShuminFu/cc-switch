//! Golden tests for the protocol bridges (CCS-201 safety net).
//!
//! Each bridge direction converts a representative request and response;
//! the output must equal the committed snapshot in `src/proxy/golden/`.
//! Regenerate intentionally changed snapshots with
//! `UPDATE_GOLDEN=1 cargo test --lib golden_tests`.

use super::codec::protocol::{
    bridge_request, bridge_response, AnthropicCodec, ChatCodec, GeminiCodec, ProtocolCodec,
    ResponsesCodec, TargetCaps,
};
use super::providers::transform::{anthropic_to_openai, openai_to_anthropic};
use super::providers::transform_codex_anthropic::{
    anthropic_response_to_responses, responses_request_to_anthropic,
};
use super::providers::transform_codex_chat::{
    chat_completion_to_response, responses_to_chat_completions,
};
use super::providers::transform_gemini::{anthropic_to_gemini, gemini_to_anthropic};
use super::providers::transform_responses::{anthropic_to_responses, responses_to_anthropic};
use serde_json::{json, Value};

/// `client ∘ upstream` request bridge with default caps (plus `caps`).
fn compose_request(
    client: &dyn ProtocolCodec,
    upstream: &dyn ProtocolCodec,
    body: Value,
    caps: &TargetCaps,
) -> Value {
    bridge_request(client, upstream, body, caps).unwrap()
}

/// `client ∘ upstream` response bridge with default caps.
fn compose_response(
    upstream: &dyn ProtocolCodec,
    client: &dyn ProtocolCodec,
    body: Value,
) -> Value {
    bridge_response(upstream, client, body, &TargetCaps::default()).unwrap()
}

fn golden_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/proxy/golden")
        .join(format!("{name}.json"))
}

pub(super) fn assert_golden(name: &str, actual: &Value) {
    let path = golden_path(name);
    let rendered = serde_json::to_string_pretty(actual).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() || !path.exists() {
        std::fs::write(&path, &rendered).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        expected, rendered,
        "bridge output for `{name}` changed; if intended, rerun with UPDATE_GOLDEN=1"
    );
}

fn anthropic_request() -> Value {
    json!({
        "model": "claude-test",
        "max_tokens": 256,
        "system": [{"type": "text", "text": "You are terse."}],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "Weather in Paris?"}]},
            {"role": "assistant", "content": [
                {"type": "text", "text": "Checking."},
                {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {"city": "Paris"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "18C, cloudy"}
            ]}
        ],
        "tools": [{
            "name": "get_weather",
            "description": "Current weather",
            "input_schema": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}
        }],
        "tool_choice": {"type": "auto"},
        "temperature": 0.2,
        "stream": false
    })
}

fn responses_request() -> Value {
    json!({
        "model": "gpt-test",
        "instructions": "You are terse.",
        "input": [
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Weather in Paris?"}]},
            {"type": "function_call", "call_id": "call_1", "name": "get_weather", "arguments": "{\"city\":\"Paris\"}"},
            {"type": "function_call_output", "call_id": "call_1", "output": "18C, cloudy"}
        ],
        "tools": [{
            "type": "function",
            "name": "get_weather",
            "description": "Current weather",
            "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}
        }],
        "tool_choice": "auto",
        "max_output_tokens": 256,
        "stream": false
    })
}

#[test]
fn anthropic_to_chat_bridge() {
    assert_golden(
        "anthropic_to_chat.request",
        &anthropic_to_openai(anthropic_request()).unwrap(),
    );
    assert_golden(
        "anthropic_to_chat.request",
        &compose_request(
            &AnthropicCodec,
            &ChatCodec,
            anthropic_request(),
            &TargetCaps::default(),
        ),
    );
    let chat_response = json!({
        "id": "chatcmpl-1", "object": "chat.completion", "model": "gpt-test",
        "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {
            "role": "assistant", "content": "Let me check.",
            "tool_calls": [{"id": "call_9", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Rome\"}"}}]
        }}],
        "usage": {"prompt_tokens": 40, "completion_tokens": 12, "prompt_tokens_details": {"cached_tokens": 8}}
    });
    assert_golden(
        "anthropic_to_chat.response",
        &compose_response(&ChatCodec, &AnthropicCodec, chat_response.clone()),
    );
    assert_golden(
        "anthropic_to_chat.response",
        &openai_to_anthropic(chat_response).unwrap(),
    );
}

#[test]
fn anthropic_to_responses_bridge() {
    assert_golden(
        "anthropic_to_responses.request",
        &anthropic_to_responses(anthropic_request(), None, false, false).unwrap(),
    );
    assert_golden(
        "anthropic_to_responses.request",
        &compose_request(
            &AnthropicCodec,
            &ResponsesCodec,
            anthropic_request(),
            &TargetCaps::default(),
        ),
    );
    let responses_response = json!({
        "id": "resp_1", "object": "response", "status": "completed", "model": "gpt-test",
        "output": [
            {"type": "message", "id": "msg_1", "role": "assistant", "content": [{"type": "output_text", "text": "Sunny."}]},
            {"type": "function_call", "id": "fc_1", "call_id": "call_2", "name": "get_weather", "arguments": "{\"city\":\"Oslo\"}"}
        ],
        "usage": {"input_tokens": 30, "output_tokens": 9, "input_tokens_details": {"cached_tokens": 4}}
    });
    assert_golden(
        "anthropic_to_responses.response",
        &compose_response(&ResponsesCodec, &AnthropicCodec, responses_response.clone()),
    );
    assert_golden(
        "anthropic_to_responses.response",
        &responses_to_anthropic(responses_response).unwrap(),
    );
}

#[test]
fn anthropic_to_gemini_bridge() {
    assert_golden(
        "anthropic_to_gemini.request",
        &anthropic_to_gemini(anthropic_request()).unwrap(),
    );
    assert_golden(
        "anthropic_to_gemini.request",
        &compose_request(
            &AnthropicCodec,
            &GeminiCodec,
            anthropic_request(),
            &TargetCaps::default(),
        ),
    );
    let gemini_response = json!({
        "candidates": [{
            "content": {"role": "model", "parts": [
                {"text": "Here you go."},
                {"functionCall": {"name": "get_weather", "args": {"city": "Lima"}}}
            ]},
            "finishReason": "STOP"
        }],
        "usageMetadata": {"promptTokenCount": 22, "candidatesTokenCount": 7, "cachedContentTokenCount": 2},
        "modelVersion": "gemini-test"
    });
    let via_codec = compose_response(&GeminiCodec, &AnthropicCodec, gemini_response.clone());
    let mut converted = gemini_to_anthropic(gemini_response).unwrap();
    let synthesized_ids = |v: &Value| {
        v["content"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| b.get("id").cloned())
            .collect::<Vec<_>>()
    };
    let mut via_codec_masked = via_codec.clone();
    for (block, id) in via_codec_masked["content"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(synthesized_ids(&converted))
    {
        if let Some(id) = id {
            block["id"] = id;
        }
    }
    assert_eq!(via_codec_masked, converted);
    // Gemini has no tool-call ids; the bridge synthesizes random ones.
    if let Some(blocks) = converted.get_mut("content").and_then(Value::as_array_mut) {
        for block in blocks {
            if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                block["id"] = json!("<synthesized>");
            }
        }
    }
    assert_golden("anthropic_to_gemini.response", &converted);
}

#[test]
fn responses_to_chat_bridge() {
    assert_golden(
        "responses_to_chat.request",
        &responses_to_chat_completions(responses_request()).unwrap(),
    );
    assert_golden(
        "responses_to_chat.request",
        &compose_request(
            &ResponsesCodec,
            &ChatCodec,
            responses_request(),
            &TargetCaps::default(),
        ),
    );
    let chat_response = json!({
        "id": "chatcmpl-2", "object": "chat.completion", "model": "gpt-test",
        "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": "18C."}}],
        "usage": {"prompt_tokens": 20, "completion_tokens": 3}
    });
    assert_golden(
        "responses_to_chat.response",
        &compose_response(&ChatCodec, &ResponsesCodec, chat_response.clone()),
    );
    assert_golden(
        "responses_to_chat.response",
        &chat_completion_to_response(chat_response).unwrap(),
    );
}

#[test]
fn responses_to_anthropic_bridge() {
    assert_golden(
        "responses_to_anthropic.request",
        &responses_request_to_anthropic(responses_request(), 32000).unwrap(),
    );
    assert_golden(
        "responses_to_anthropic.request",
        &compose_request(
            &ResponsesCodec,
            &AnthropicCodec,
            responses_request(),
            &TargetCaps {
                default_max_tokens: 32000,
                ..Default::default()
            },
        ),
    );
    let anthropic_response = json!({
        "id": "msg_9", "type": "message", "role": "assistant", "model": "claude-test",
        "content": [
            {"type": "text", "text": "Done."},
            {"type": "tool_use", "id": "toolu_7", "name": "get_weather", "input": {"city": "Nice"}}
        ],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 15, "output_tokens": 6, "cache_read_input_tokens": 3}
    });
    assert_golden(
        "responses_to_anthropic.response",
        &compose_response(&AnthropicCodec, &ResponsesCodec, anthropic_response.clone()),
    );
    assert_golden(
        "responses_to_anthropic.response",
        &anthropic_response_to_responses(anthropic_response).unwrap(),
    );
}

// ---------------------------------------------------------------------------
// Rich fixtures: every content-block kind, tool_choice form, usage shape and
// stop reason each bridge direction maps (CCS-201 port safety net).
// ---------------------------------------------------------------------------

fn rich_anthropic_request(model: &str) -> Value {
    json!({
        "model": model,
        "max_tokens": 4096,
        "system": [
            {"type": "text", "text": "x-anthropic-billing-header: cch=1\nYou are helpful."},
            {"type": "text", "text": "Be brief.", "cache_control": {"type": "ephemeral"}}
        ],
        "messages": [
            {"role": "user", "content": "plain string turn"},
            {"role": "user", "content": [
                {"type": "text", "text": "Look:"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "AAAA"}},
                {"type": "image", "source": {"type": "url", "url": "https://example.com/a.png"}},
                {"type": "document", "title": "spec.pdf", "source": {"type": "base64", "media_type": "application/pdf", "data": "UERG"}}
            ]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "plan", "signature": "sig-1"},
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "text", "text": "Calling tools."},
                {"type": "tool_use", "id": "toolu_a", "name": "get_weather", "input": {"city": "Paris", "units": {"b": 1, "a": 2}}},
                {"type": "tool_use", "id": "toolu_b", "name": "Read", "input": {"file_path": "/x"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_a", "content": [
                    {"type": "text", "text": "18C"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "BBBB"}}
                ]},
                {"type": "tool_result", "tool_use_id": "toolu_b", "is_error": true, "content": "not found"},
                {"type": "text", "text": "continue"}
            ]},
            {"role": "assistant", "content": [{"type": "text", "text": "ok"}]},
            {"role": "user", "content": null}
        ],
        "tools": [
            {"name": "get_weather", "description": "Weather", "input_schema": {"properties": {"city": {"type": "string", "format": "uri"}, "list": {"type": "array", "items": {"type": "string", "format": "uri"}}}}},
            {"name": "Read", "input_schema": {"type": "object", "properties": {"file_path": {"type": "string"}}}},
            {"type": "BatchTool", "name": "batch"}
        ],
        "tool_choice": {"type": "any"},
        "temperature": 0.5,
        "top_p": 0.9,
        "stop_sequences": ["END"],
        "thinking": {"type": "enabled", "budget_tokens": 8000},
        "stream": true
    })
}

fn gemini_safe_anthropic_request() -> Value {
    let mut request = rich_anthropic_request("gemini-test");
    // Gemini Native only accepts base64 sources.
    request["messages"][1]["content"]
        .as_array_mut()
        .unwrap()
        .remove(2);
    // Gemini rejects null content.
    request["messages"].as_array_mut().unwrap().pop();
    request["tool_choice"] = json!({"type": "tool", "name": "get_weather"});
    request
}

#[test]
fn rich_anthropic_request_bridges() {
    use super::providers::transform::anthropic_to_openai_with_reasoning_content;

    let mut map = serde_json::Map::new();
    map.insert(
        "chat_generic".into(),
        anthropic_to_openai(rich_anthropic_request("gpt-5-test")).unwrap(),
    );
    map.insert(
        "chat_reasoning_content".into(),
        anthropic_to_openai_with_reasoning_content(rich_anthropic_request("o3-test"), true)
            .unwrap(),
    );
    map.insert(
        "responses".into(),
        anthropic_to_responses(
            rich_anthropic_request("gpt-5-test"),
            Some("key-1"),
            false,
            false,
        )
        .unwrap(),
    );
    map.insert(
        "responses_codex_oauth_fast".into(),
        anthropic_to_responses(rich_anthropic_request("gpt-5-test"), None, true, true).unwrap(),
    );
    map.insert(
        "gemini".into(),
        anthropic_to_gemini(gemini_safe_anthropic_request())
            .unwrap_or_else(|e| json!({"error": e.to_string()})),
    );
    for (name, choice) in [
        ("tc_string_any", json!("any")),
        ("tc_string_auto", json!("auto")),
        ("tc_none", json!({"type": "none"})),
        ("tc_auto", json!({"type": "auto"})),
        ("tc_tool", json!({"type": "tool", "name": "get_weather"})),
        ("tc_unknown", json!({"type": "mystery"})),
        ("tc_number", json!(7)),
    ] {
        let mut request = anthropic_request();
        request["tool_choice"] = choice;
        let chat = anthropic_to_openai(request.clone()).unwrap();
        let responses = anthropic_to_responses(request.clone(), None, false, false).unwrap();
        let gemini = match anthropic_to_gemini(request) {
            Ok(v) => v.get("toolConfig").cloned().unwrap_or(Value::Null),
            Err(e) => json!({"error": e.to_string()}),
        };
        map.insert(
            name.into(),
            json!({
                "chat": chat.get("tool_choice"),
                "responses": responses.get("tool_choice"),
                "gemini": gemini
            }),
        );
    }
    for (name, extra) in [
        ("effort_max", json!({"output_config": {"effort": "max"}})),
        (
            "effort_bogus",
            json!({"output_config": {"effort": "bogus"}}),
        ),
        (
            "thinking_adaptive",
            json!({"thinking": {"type": "adaptive"}}),
        ),
        (
            "thinking_low",
            json!({"thinking": {"type": "enabled", "budget_tokens": 1000}}),
        ),
        (
            "thinking_nobudget",
            json!({"thinking": {"type": "enabled"}}),
        ),
        (
            "system_string",
            json!({"system": "x-anthropic-billing-header: a\r\n\r\nSys"}),
        ),
    ] {
        let mut request = anthropic_request();
        request["model"] = json!("gpt-5-test");
        for (k, v) in extra.as_object().unwrap() {
            request[k] = v.clone();
        }
        map.insert(
            name.into(),
            json!({
                "chat": anthropic_to_openai(request.clone()).unwrap(),
                "responses": anthropic_to_responses(request, None, false, false).unwrap()
            }),
        );
    }
    assert_golden("rich_anthropic_request", &Value::Object(map));
}

#[test]
fn rich_upstream_responses_to_anthropic() {
    let mut map = serde_json::Map::new();
    let chat_cases = [
        (
            "chat_reasoning_refusal",
            json!({
                "id": "c1", "model": "m",
                "choices": [{"finish_reason": "stop", "message": {
                    "reasoning_content": "deep",
                    "content": [{"type": "text", "text": "A"}, {"type": "refusal", "refusal": "R"}, {"type": "output_text", "text": "B"}],
                    "refusal": "top-level refusal"
                }}],
                "usage": {"prompt_tokens": 100, "completion_tokens": 5, "cache_read_input_tokens": 20, "prompt_tokens_details": {"cached_tokens": 99, "cache_write_tokens": 7}}
            }),
        ),
        (
            "chat_legacy_function_call",
            json!({
                "id": "c2", "model": "m",
                "choices": [{"finish_reason": "function_call", "message": {"content": null, "function_call": {"name": "f", "arguments": "{\"a\":1}"}}}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 2, "input_tokens_details": {"cache_write_tokens": 3}}
            }),
        ),
        (
            "chat_no_finish_tool",
            json!({
                "id": "c3", "model": "m",
                "choices": [{"message": {"content": "", "tool_calls": [{"id": "t", "function": {"name": "g", "arguments": "not json"}}]}}]
            }),
        ),
        (
            "chat_length_unknown",
            json!({"choices": [{"finish_reason": "length", "message": {"content": "cut"}}]}),
        ),
        (
            "chat_weird_finish",
            json!({
                "choices": [{"finish_reason": "weird", "message": {"content": "x"}}],
                "usage": {"prompt_tokens": 5, "completion_tokens": 1, "cache_creation_input_tokens": 2}
            }),
        ),
    ];
    for (name, body) in chat_cases {
        map.insert(name.into(), openai_to_anthropic(body).unwrap());
    }
    let responses_cases = [
        (
            "responses_reasoning_incomplete",
            json!({
                "id": "r1", "model": "m", "status": "incomplete",
                "incomplete_details": {"reason": "max_output_tokens"},
                "output": [
                    {"type": "reasoning", "id": "rs", "summary": [{"type": "summary_text", "text": "think"}], "encrypted_content": "enc"},
                    {"type": "reasoning", "id": "rs2", "summary": [{"type": "summary_text", "text": "plain"}]},
                    {"type": "message", "content": [{"type": "output_text", "text": "Hi"}, {"type": "refusal", "refusal": "no"}]},
                    {"type": "function_call", "call_id": "c", "name": "Read", "arguments": "{\"file_path\":\"/a\",\"pages\":\"\"}"},
                    {"type": "function_call", "call_id": "d", "name": "broken", "arguments": "{\"half"},
                    {"type": "function_call", "call_id": "e", "name": "arr", "arguments": "[1]"}
                ],
                "usage": {"prompt_tokens": 50, "completion_tokens": 5, "prompt_tokens_details": {"cached_tokens": 10}, "cache_creation": {"x": 1}}
            }),
        ),
        (
            "responses_content_filter",
            json!({
                "id": "r2", "status": "incomplete", "incomplete_details": {"reason": "content_filter"},
                "output": [], "usage": {}
            }),
        ),
        (
            "responses_tool_completed",
            json!({
                "id": "r3", "status": "completed",
                "output": [{"type": "function_call", "call_id": "c", "name": "f", "arguments": ""}],
                "usage": {"input_tokens": 9, "output_tokens": 0, "input_tokens_details": {"cache_write_tokens": 4}, "cache_read_input_tokens": 2}
            }),
        ),
        (
            "responses_failed",
            json!({"status": "failed", "error": {"message": "boom"}, "output": []}),
        ),
        (
            "responses_cancelled",
            json!({"status": "cancelled", "output": []}),
        ),
        (
            "responses_error_envelope",
            json!({"error": "bad", "output": []}),
        ),
        (
            "responses_invalid_args_completed",
            json!({
                "status": "completed", "output": [{"type": "function_call", "call_id": "c", "name": "f", "arguments": "{bad"}]
            }),
        ),
        ("responses_no_output", json!({"status": "completed"})),
    ];
    for (name, body) in responses_cases {
        map.insert(
            name.into(),
            responses_to_anthropic(body).unwrap_or_else(|e| json!({"error": e.to_string()})),
        );
    }
    let gemini_cases = [
        (
            "gemini_blocked",
            json!({"responseId": "g1", "modelVersion": "g", "promptFeedback": {"blockReason": "OTHER"}}),
        ),
        (
            "gemini_max_tokens",
            json!({
                "candidates": [{"content": {"parts": [{"text": "hidden", "thought": true}, {"text": ""}, {"text": "visible"}]}, "finishReason": "MAX_TOKENS"}],
                "usageMetadata": {"promptTokenCount": 3, "totalTokenCount": 9}
            }),
        ),
        (
            "gemini_safety",
            json!({"candidates": [{"content": {"parts": []}, "finishReason": "SAFETY"}]}),
        ),
        ("gemini_no_candidates", json!({"candidates": []})),
    ];
    for (name, body) in gemini_cases {
        map.insert(
            name.into(),
            gemini_to_anthropic(body).unwrap_or_else(|e| json!({"error": e.to_string()})),
        );
    }
    assert_golden("rich_upstream_to_anthropic", &Value::Object(map));
}

fn rich_responses_request() -> Value {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    let thinking = json!({"type": "thinking", "thinking": "prior", "signature": "sig-9"});
    let encrypted = format!(
        "ccswitch-anthropic-thinking-v1:{}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&thinking).unwrap())
    );
    json!({
        "model": "gpt-5-test",
        "instructions": [{"type": "input_text", "text": "Rule one."}, "Rule two.", {"text": ""}],
        "input": [
            {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "Dev note"}]},
            {"type": "message", "role": "user", "content": [
                {"type": "input_text", "text": "See image"},
                {"type": "input_image", "image_url": "data:image/png;base64,QUJD"},
                {"type": "input_image", "image_url": {"url": "https://example.com/i.png"}},
                {"type": "input_file", "filename": "a.pdf", "file_data": "data:application/pdf;base64,UERG"},
                {"type": "input_file", "file_url": "https://example.com/b.pdf"}
            ]},
            {"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "thought A"}], "encrypted_content": encrypted},
            {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Working "}, {"type": "refusal", "refusal": "partly"}]},
            {"type": "function_call", "call_id": "call_1", "name": "shell", "arguments": "{\"cmd\":\"ls\"}"},
            {"type": "function_call", "call_id": "call_2", "name": "lookup", "namespace": "mcp", "arguments": "{}"},
            {"type": "custom_tool_call", "call_id": "call_3", "name": "apply_patch", "input": "*** Begin"},
            {"type": "tool_search_call", "call_id": "call_4", "arguments": {"query": "jira"}},
            {"type": "function_call_output", "call_id": "call_1", "output": "{\"b\":1,\"a\":2}"},
            {"type": "function_call_output", "call_id": "call_2", "output": [
                {"type": "input_text", "text": "[cc-switch:tool-result-error]"},
                {"type": "input_text", "text": "failed"},
                {"type": "input_image", "image_url": "data:image/png;base64,WFla"}
            ]},
            {"type": "custom_tool_call_output", "call_id": "call_3", "output": "patched"},
            {"type": "tool_search_output", "call_id": "call_4", "tools": [{"type": "function", "name": "jira_create", "parameters": {"type": "object"}}]},
            {"type": "function_call", "call_id": "call_5", "name": "shell", "arguments": "{\"cmd\":", "status": "incomplete"},
            {"type": "message", "role": "user", "content": "next please"},
            {"type": "reasoning", "summary": [{"type": "summary_text", "text": "trailing"}]}
        ],
        "tools": [
            {"type": "function", "name": "shell", "description": "Run", "parameters": {"type": "object", "properties": {"cmd": {"type": "string"}}}, "strict": true},
            {"type": "function", "name": "nullparams", "parameters": null},
            {"type": "custom", "name": "apply_patch", "description": "patch", "format": {"type": "grammar"}},
            {"type": "tool_search"},
            {"type": "namespace", "name": "mcp", "tools": [{"type": "function", "name": "lookup", "parameters": {"type": "object"}}]},
            {"type": "web_search"}
        ],
        "tool_choice": "required",
        "parallel_tool_calls": false,
        "reasoning": {"effort": "high"},
        "temperature": 0.3,
        "top_p": 0.8,
        "max_output_tokens": 2048,
        "stream": true,
        "store": false,
        "metadata": {"k": "v"}
    })
}

#[test]
fn rich_responses_request_bridges() {
    use super::providers::transform_codex_chat::responses_to_chat_completions_with_reasoning;

    let mut map = serde_json::Map::new();
    map.insert(
        "chat_default".into(),
        responses_to_chat_completions(rich_responses_request()).unwrap(),
    );
    for (name, config) in [
        (
            "chat_deepseek",
            json!({"supportsThinking": true, "supportsEffort": true, "effortValueMode": "deepseek"}),
        ),
        (
            "chat_openrouter",
            json!({"supportsEffort": true, "effortParam": "reasoning.effort", "effortValueMode": "openrouter", "thinkingParam": "enable_thinking"}),
        ),
        (
            "chat_split",
            json!({"supportsThinking": true, "thinkingParam": "reasoning_split"}),
        ),
    ] {
        let config: crate::provider::CodexChatReasoningConfig =
            serde_json::from_value(config).unwrap();
        map.insert(
            name.into(),
            responses_to_chat_completions_with_reasoning(rich_responses_request(), Some(&config))
                .unwrap(),
        );
    }
    map.insert(
        "anthropic".into(),
        responses_request_to_anthropic(rich_responses_request(), 32000)
            .unwrap_or_else(|e| json!({"error": e.to_string()})),
    );
    for (name, choice) in [
        ("tc_auto", json!("auto")),
        ("tc_none", json!("none")),
        ("tc_weird", json!("weird")),
        (
            "tc_function",
            json!({"type": "function", "name": "get_weather"}),
        ),
        (
            "tc_custom",
            json!({"type": "custom", "name": "get_weather"}),
        ),
        ("tc_tool_search", json!({"type": "tool_search"})),
        ("tc_allowed", json!({"type": "allowed_tools", "tools": []})),
        ("tc_number", json!(3)),
    ] {
        let mut request = responses_request();
        request["tool_choice"] = choice;
        map.insert(
            name.into(),
            json!({
                "chat": responses_to_chat_completions(request.clone()).unwrap().get("tool_choice"),
                "anthropic": responses_request_to_anthropic(request, 32000).unwrap().get("tool_choice")
            }),
        );
    }
    for (name, effort) in [
        ("effort_none", "none"),
        ("effort_minimal", "minimal"),
        ("effort_xhigh", "xhigh"),
    ] {
        let mut request = responses_request();
        request["reasoning"] = json!({ "effort": effort });
        request["max_output_tokens"] = json!(40000);
        request["temperature"] = json!(0.1);
        map.insert(
            name.into(),
            responses_request_to_anthropic(request, 32000).unwrap(),
        );
    }
    assert_golden("rich_responses_request", &Value::Object(map));
}

#[test]
fn rich_upstream_responses_to_codex() {
    use super::providers::transform_codex_anthropic::anthropic_response_to_responses_with_context;
    use super::providers::transform_codex_chat::{
        build_codex_tool_context_from_request, chat_completion_to_response_with_context,
    };

    let context = build_codex_tool_context_from_request(&rich_responses_request());
    let mut map = serde_json::Map::new();
    let chat_cases = [
        (
            "chat_think_tools",
            json!({
                "id": "chatcmpl-x", "model": "m", "created": 99,
                "choices": [{"finish_reason": "tool_calls", "message": {
                    "content": "<think>hidden plan</think>Visible",
                    "tool_calls": [
                        {"id": "call_a", "function": {"name": "shell", "arguments": "{\"b\":1, \"a\":2}"}},
                        {"function": {"name": "", "arguments": "{}"}},
                        {"function": {"name": "apply_patch", "arguments": "{\"input\":\"diff\"}"}}
                    ]
                }}],
                "usage": {"prompt_tokens": 30, "completion_tokens": 7, "total_tokens": 37, "prompt_tokens_details": {"cached_tokens": 5, "cache_write_tokens": 2}, "completion_tokens_details": {"accepted_prediction_tokens": 1}, "cache_read_input_tokens": 5}
            }),
        ),
        (
            "chat_parts_length",
            json!({
                "id": "resp_keep", "model": "m",
                "choices": [{"finish_reason": "length", "message": {
                    "reasoning_content": "r",
                    "content": [{"type": "text", "text": "a"}, {"type": "refusal", "refusal": "b"}],
                    "refusal": "c",
                    "function_call": {"name": "legacy", "arguments": "{}"}
                }}],
                "usage": {"input_tokens": 4, "output_tokens": 1, "cache_creation_input_tokens": 3}
            }),
        ),
        (
            "chat_legacy_function",
            json!({
                "choices": [{"finish_reason": "function_call", "message": {"content": null, "function_call": {"id": "", "name": "tool_search", "arguments": "plain words"}}}]
            }),
        ),
    ];
    for (name, body) in chat_cases {
        map.insert(
            name.into(),
            chat_completion_to_response_with_context(body, &context).unwrap(),
        );
    }
    let anthropic_cases = [
        (
            "anthropic_thinking_tools",
            json!({
                "id": "msg_1", "model": "claude-test",
                "content": [
                    {"type": "text", "text": "Before"},
                    {"type": "thinking", "thinking": "why", "signature": "s"},
                    {"type": "thinking", "thinking": "unsigned"},
                    {"type": "redacted_thinking", "data": "d"},
                    {"type": "text", "text": "Mid"},
                    {"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {"file_path": "/a", "pages": ""}},
                    {"type": "tool_use", "id": "toolu_2", "name": "apply_patch", "input": {"input": "x"}},
                    {"type": "text", "text": "After"}
                ],
                "stop_reason": "max_tokens",
                "usage": {"input_tokens": 10, "output_tokens": 3, "cache_read_input_tokens": 4, "cache_creation_input_tokens": 2, "output_tokens_details": {"thinking_tokens": 1}}
            }),
        ),
        (
            "anthropic_refusal",
            json!({"id": "resp_x", "content": [], "stop_reason": "refusal"}),
        ),
        (
            "anthropic_pause",
            json!({"content": [{"type": "text", "text": "p"}], "stop_reason": "pause_turn", "usage": null}),
        ),
        (
            "anthropic_context_window",
            json!({"id": "m", "stop_reason": "model_context_window_exceeded"}),
        ),
        (
            "anthropic_error",
            json!({"type": "error", "error": {"type": "overloaded_error", "message": "busy"}}),
        ),
    ];
    for (name, body) in anthropic_cases {
        map.insert(
            name.into(),
            anthropic_response_to_responses_with_context(body, &context)
                .unwrap_or_else(|e| json!({"error": e.to_string()})),
        );
    }
    assert_golden("rich_upstream_to_codex", &Value::Object(map));
}

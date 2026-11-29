//! Golden tests for the protocol bridges (CCS-201 safety net).
//!
//! Each bridge direction converts a representative request and response;
//! the output must equal the committed snapshot in `src/proxy/golden/`.
//! Regenerate intentionally changed snapshots with
//! `UPDATE_GOLDEN=1 cargo test --lib golden_tests`.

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

fn golden_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/proxy/golden")
        .join(format!("{name}.json"))
}

fn assert_golden(name: &str, actual: &Value) {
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
        &openai_to_anthropic(chat_response).unwrap(),
    );
}

#[test]
fn anthropic_to_responses_bridge() {
    assert_golden(
        "anthropic_to_responses.request",
        &anthropic_to_responses(anthropic_request(), None, false, false).unwrap(),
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
        &responses_to_anthropic(responses_response).unwrap(),
    );
}

#[test]
fn anthropic_to_gemini_bridge() {
    assert_golden(
        "anthropic_to_gemini.request",
        &anthropic_to_gemini(anthropic_request()).unwrap(),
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
    let mut converted = gemini_to_anthropic(gemini_response).unwrap();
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
    let chat_response = json!({
        "id": "chatcmpl-2", "object": "chat.completion", "model": "gpt-test",
        "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": "18C."}}],
        "usage": {"prompt_tokens": 20, "completion_tokens": 3}
    });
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
        &anthropic_response_to_responses(anthropic_response).unwrap(),
    );
}

//! Differential tests: IR pipeline vs the pre-REF-04 transforms.
//!
//! The corpus (`src-tauri/tests/fixtures/bridge/anthropic_chat_corpus.jsonl`)
//! was harvested from every body the existing unit tests passed through
//! `anthropic_to_openai*` / `openai_to_anthropic` (transform.rs, claude.rs,
//! handlers), deduplicated, plus the hand-written edge cases below. Each line
//! is `{"kind": "a2o" | "o2a", "body": …}`.
//!
//! Parity is checked on the serialized JSON string (serde_json is built with
//! `preserve_order`, so key order is part of the contract).

use super::legacy_oracle;
use crate::proxy::providers::transform;
use serde_json::{json, Value};

const CORPUS: &str = include_str!("../../../../tests/fixtures/bridge/anthropic_chat_corpus.jsonl");

fn corpus() -> Vec<(String, Value)> {
    let mut cases: Vec<(String, Value)> = CORPUS
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: Value = serde_json::from_str(l).expect("corpus line is JSON");
            (
                v["kind"].as_str().expect("kind").to_string(),
                v["body"].clone(),
            )
        })
        .collect();
    cases.extend(extra_requests().into_iter().map(|b| ("a2o".to_string(), b)));
    cases.extend(
        extra_responses()
            .into_iter()
            .map(|b| ("o2a".to_string(), b)),
    );
    cases
}

/// Edge cases the unit-test fixtures do not exercise (or only partially).
fn extra_requests() -> Vec<Value> {
    vec![
        json!({}),
        json!({"model": 42, "messages": "not-an-array"}),
        json!({"model": "gpt-4o", "system": "x-anthropic-billing-header: cch=1\n\nReal system", "messages": []}),
        json!({"model": "gpt-4o", "system": "x-anthropic-billing-header: cch=1", "messages": []}),
        json!({"model": "gpt-4o", "system": [{"type": "text", "text": "x-anthropic-billing-header: a\r\nKeep"}, {"type": "text", "text": ""}, {"no_text": true}, {"text": "Second"}], "messages": [{"role": "system", "content": "inline"}]}),
        json!({"model": "gpt-4o", "system": {"weird": true}, "messages": [{"content": "no role"}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "user"}, {"role": "user", "content": null}, {"role": "user", "content": 7}, {"role": "user", "content": {"type": "text", "text": "obj"}}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "user", "content": []}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "user", "content": [{"type": "text"}, {"type": "unknown", "text": "x"}, {"text": "untyped"}]}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "user", "content": [{"type": "image"}, {"type": "image", "source": null}, {"type": "image", "source": {"data": "AAA"}}, {"type": "image", "source": {"media_type": "image/jpeg", "data": "BBB"}}]}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "user", "content": [{"type": "image", "source": {"type": "base64", "media_type": "image/webp", "data": "CCC"}}]}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "assistant", "content": [{"type": "tool_use"}, {"type": "tool_use", "id": "t1", "name": "n", "input": {"b": 1, "a": [2, {"d": 3, "c": 4}]}}]}]}),
        json!({"model": "gpt-4o", "messages": [{"role": "user", "content": [{"type": "tool_result"}, {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "r"}]}, {"type": "tool_result", "tool_use_id": "t2", "content": {"z": 1, "a": 2}}, {"type": "tool_result", "tool_use_id": "t3", "content": null}, {"type": "text", "text": "after"}]}]}),
        json!({"model": "deepseek-chat", "messages": [{"role": "assistant", "content": [{"type": "thinking", "thinking": ""}, {"type": "thinking", "thinking": "a"}, {"type": "thinking", "thinking": "b"}, {"type": "redacted_thinking", "data": "enc"}, {"type": "tool_use", "id": "t", "name": "n", "input": {}}]}]}),
        json!({"model": "deepseek-chat", "messages": [{"role": "assistant", "content": [{"type": "redacted_thinking", "data": "enc"}, {"type": "tool_use", "id": "t", "name": "n"}]}, {"role": "user", "content": [{"type": "redacted_thinking"}, {"type": "tool_use", "id": "u", "name": "n"}]}]}),
        json!({"model": "deepseek-chat", "messages": [{"role": "assistant", "content": [{"type": "thinking", "thinking": "only thinking"}]}]}),
        json!({"model": "o3-mini", "max_tokens": 100, "temperature": 0.5, "top_p": 0.9, "stop_sequences": ["x"], "stream": true, "thinking": {"type": "enabled", "budget_tokens": 2000}, "messages": []}),
        json!({"model": "o1", "max_tokens": "big", "thinking": {"type": "adaptive"}, "messages": []}),
        json!({"model": "gpt-5.4", "output_config": {"effort": "max"}, "thinking": {"type": "enabled"}, "messages": []}),
        json!({"model": "gpt-5", "output_config": {"effort": "weird"}, "messages": []}),
        json!({"model": "gpt-4o", "thinking": {"type": "enabled", "budget_tokens": 20000}, "stream": false, "messages": []}),
        json!({"model": "gpt-4o", "tools": [], "messages": []}),
        json!({"model": "gpt-4o", "tools": [{"type": "BatchTool", "name": "b"}], "messages": []}),
        json!({"model": "gpt-4o", "tools": [{"name": "a"}, {"name": "b", "description": "d", "input_schema": {"properties": {"u": {"type": "string", "format": "uri"}, "l": {"type": "array", "items": {"type": "string", "format": "uri"}}}}}, {"description": null, "input_schema": {"type": "object"}}, {"type": "BatchTool"}], "messages": []}),
        json!({"model": "gpt-4o", "tools": "nope", "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": "any", "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": "auto", "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": "none", "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": "custom", "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": {"type": "any", "disable_parallel_tool_use": true}, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": {"type": "auto"}, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": {"type": "none"}, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": {"type": "tool", "name": "get_weather"}, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": {"type": "tool"}, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": {"type": "mystery", "x": 1}, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": 5, "messages": []}),
        json!({"model": "gpt-4o", "tool_choice": null, "messages": []}),
        json!({"messages": [{"role": "user", "content": "no model"}], "max_tokens": 10}),
    ]
}

fn extra_responses() -> Vec<Value> {
    vec![
        json!({}),
        json!({"choices": "x"}),
        json!({"choices": []}),
        json!({"choices": [{}]}),
        json!({"choices": [{"message": {}}]}),
        json!({"id": 5, "model": null, "choices": [{"message": {"content": ""}, "finish_reason": "stop"}]}),
        json!({"choices": [{"message": {"content": "hi", "reasoning_content": "think", "refusal": "nope"}, "finish_reason": "length"}], "usage": null}),
        json!({"choices": [{"message": {"content": "hi", "reasoning_content": ""}, "finish_reason": "content_filter"}]}),
        json!({"choices": [{"message": {"content": [{"type": "text", "text": "a"}, {"type": "output_text", "text": "b"}, {"type": "text", "text": ""}, {"type": "refusal", "refusal": "r"}, {"type": "refusal", "refusal": ""}, {"type": "image_url"}, {"text": "untyped"}]}, "finish_reason": "unknown_reason"}]}),
        json!({"choices": [{"message": {"content": 42}}]}),
        json!({"choices": [{"message": {"tool_calls": []}, "finish_reason": null}]}),
        json!({"choices": [{"message": {"tool_calls": [{}], "function_call": {"name": "ignored"}}}]}),
        json!({"choices": [{"message": {"tool_calls": [{"id": "c1", "function": {"name": "f", "arguments": "{\"b\":1,\"a\":2}"}}, {"id": "c2", "function": {"name": "g", "arguments": "not json"}}, {"id": "c3", "function": {"name": "h", "arguments": {"obj": true}}}]}, "finish_reason": "tool_calls"}]}),
        json!({"choices": [{"message": {"function_call": {"name": "f", "arguments": "{\"x\":1}"}}}]}),
        json!({"choices": [{"message": {"function_call": {"id": "fc", "arguments": {"y": 2}}}, "finish_reason": "function_call"}]}),
        json!({"choices": [{"message": {"function_call": {"arguments": [1, 2]}}}]}),
        json!({"choices": [{"message": {"function_call": {"arguments": 3}}}]}),
        json!({"choices": [{"message": {"function_call": {"name": ""}}}]}),
        json!({"choices": [{"message": {"function_call": null}}]}),
        json!({"choices": [{"message": {"content": "x"}}], "usage": {"prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": {"cached_tokens": 80, "cache_write_tokens": 5}}}),
        json!({"choices": [{"message": {"content": "x"}}], "usage": {"prompt_tokens": 10, "completion_tokens": 1, "cache_read_input_tokens": 60, "cache_creation_input_tokens": 3}}),
        json!({"choices": [{"message": {"content": "x"}}], "usage": {"prompt_tokens": 10, "input_tokens_details": {"cache_write_tokens": 4}}}),
        json!({"choices": [{"message": {"content": "x"}}, {"message": {"content": "second choice ignored"}}]}),
    ]
}

fn render(result: Result<Value, crate::proxy::error::ProxyError>) -> String {
    match result {
        Ok(v) => format!("ok:{}", serde_json::to_string(&v).unwrap()),
        Err(e) => format!("err:{e}"),
    }
}

#[test]
fn corpus_has_at_least_thirty_cases_per_direction() {
    let cases = corpus();
    let a2o = cases.iter().filter(|(k, _)| k == "a2o").count();
    let o2a = cases.iter().filter(|(k, _)| k == "o2a").count();
    assert!(a2o >= 30, "a2o corpus too small: {a2o}");
    assert!(o2a >= 30, "o2a corpus too small: {o2a}");
}

#[test]
fn anthropic_to_openai_chat_ir_matches_legacy_byte_for_byte() {
    let mut checked = 0;
    for (kind, body) in corpus() {
        if kind != "a2o" {
            continue;
        }
        for preserve in [false, true] {
            let new = render(transform::anthropic_to_openai_with_reasoning_content(
                body.clone(),
                preserve,
            ));
            let old = render(legacy_oracle::anthropic_to_openai_with_reasoning_content(
                body.clone(),
                preserve,
            ));
            assert_eq!(new, old, "preserve={preserve} body={body}");
            checked += 1;
        }
    }
    assert!(checked >= 60);
}

#[test]
fn openai_chat_to_anthropic_ir_matches_legacy_byte_for_byte() {
    let mut checked = 0;
    for (kind, body) in corpus() {
        if kind != "o2a" {
            continue;
        }
        let new = render(transform::openai_to_anthropic(body.clone()));
        let old = render(legacy_oracle::openai_to_anthropic(body.clone()));
        assert_eq!(new, old, "body={body}");
        checked += 1;
    }
    assert!(checked >= 30);
}

/// Error paths must agree too (the corpus covers all three decode errors).
#[test]
fn openai_chat_decode_errors_match_legacy() {
    for body in [json!({}), json!({"choices": []}), json!({"choices": [{}]})] {
        let new = render(transform::openai_to_anthropic(body.clone()));
        assert!(new.starts_with("err:"), "{new}");
        assert_eq!(new, render(legacy_oracle::openai_to_anthropic(body)));
    }
}

//! 新旧路径对照测试（REF-13 PR 2 的 golden parity 要求）。
//!
//! 对每个输入同时运行旧实现（`transform::legacy_*` / `streaming::legacy_*`）与
//! 规范化路径（`Anthropic.decode → canonical → Chat.encode` 及反向），比较
//! **序列化后的字节**（`serde_json` 开启了 `preserve_order`，键顺序也必须一致）。
//! 流式比较的是逐 chunk 的输出。

use super::{anthropic_request_to_chat, chat_response_to_anthropic, chat_stream_to_anthropic};
use crate::proxy::providers::streaming::legacy_create_anthropic_sse_stream;
use crate::proxy::providers::transform::{legacy_anthropic_to_openai, legacy_openai_to_anthropic};
use bytes::Bytes;
use futures::stream::{self, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;

fn outcome(result: Result<Value, crate::proxy::error::ProxyError>) -> String {
    match result {
        Ok(v) => serde_json::to_string(&v).unwrap(),
        Err(e) => format!("error: {e}"),
    }
}

fn assert_request_parity(label: &str, input: &Value) {
    for preserve in [false, true] {
        let legacy = outcome(legacy_anthropic_to_openai(input.clone(), preserve));
        let canonical = outcome(anthropic_request_to_chat(input.clone(), preserve));
        assert_eq!(
            legacy, canonical,
            "request parity mismatch for {label} (preserve_reasoning_content={preserve})"
        );
    }
}

fn assert_response_parity(label: &str, input: &Value) {
    let legacy = outcome(legacy_openai_to_anthropic(input.clone()));
    let canonical = outcome(chat_response_to_anthropic(input.clone()));
    assert_eq!(legacy, canonical, "response parity mismatch for {label}");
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
            (path.display().to_string(), fixture["input"].clone())
        })
        .collect()
}

#[test]
fn golden_anthropic_to_openai_fixtures_match_legacy() {
    let inputs = golden_inputs("anthropic_to_openai");
    assert!(inputs.len() >= 9, "INFRA-09 Claude→Chat fixtures missing");
    for (label, input) in &inputs {
        assert_request_parity(label, input);
    }
}

fn request_corpus() -> Vec<Value> {
    vec![
        json!({}),
        json!({"model": 42, "messages": "not-an-array", "system": 7}),
        json!({
            "model": "claude-3-5-sonnet",
            "system": "x-anthropic-billing-header: cch=abc\r\n\r\nReal system",
            "messages": [{"role": "user", "content": "hi"}]
        }),
        json!({
            "model": "gpt-5.1",
            "system": [
                {"type": "text", "text": "x-anthropic-billing-header: cch=1"},
                {"type": "text", "text": "A"},
                {"type": "text", "text": ""},
                {"type": "image"},
                {"type": "text", "text": "B", "cache_control": {"type": "ephemeral"}}
            ],
            "messages": [
                {"role": "system", "content": [{"type": "text", "text": "C"}]},
                {"role": "system", "content": "D"},
                {"content": "role missing"},
                {"role": 5, "content": null},
                {"role": "user"},
                {"role": "user", "content": 12},
                {"role": "user", "content": {"weird": true}},
                {"role": "user", "content": ""},
                {"role": "user", "content": []},
                {"role": "developer", "content": "custom role"}
            ],
            "output_config": {"effort": "max"},
            "max_tokens": null,
            "temperature": "hot",
            "top_p": 0.5,
            "stop_sequences": ["\n\nHuman:"],
            "stream": "yes"
        }),
        json!({
            "model": "o3-mini",
            "max_tokens": 2048,
            "thinking": {"type": "enabled", "budget_tokens": 20000},
            "messages": [{"role": "user", "content": "x"}],
            "system": "only one"
        }),
        json!({
            "model": "gpt-5",
            "thinking": {"type": "adaptive"},
            "messages": [
                {"role": "user", "content": "first"},
                {"role": "system", "content": "late single system"}
            ]
        }),
        json!({
            "model": "gpt-5-codex",
            "thinking": {"type": "enabled"},
            "output_config": {"effort": "bogus"},
            "messages": []
        }),
        json!({
            "model": "gpt-4o",
            "thinking": {"type": "enabled", "budget_tokens": 1000},
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "step 1", "signature": "sig"},
                    {"type": "thinking", "thinking": ""},
                    {"type": "thinking", "thinking": 3},
                    {"type": "redacted_thinking", "data": "enc"},
                    {"type": "text", "text": "calling"},
                    {"type": "tool_use", "id": "toolu_1", "name": "read", "input": {"b": 1, "a": [2, {"z": 0, "y": 1}]}},
                    {"type": "tool_use"},
                    {"type": "server_tool_use", "id": "x"}
                ]},
                {"role": "assistant", "content": [
                    {"type": "redacted_thinking", "data": "enc"},
                    {"type": "tool_use", "id": "toolu_2", "name": "w", "input": {}}
                ]},
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "toolu_3", "name": "w"}
                ]},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "only thinking"}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_1", "content": "ok"},
                    {"type": "tool_result", "tool_use_id": "toolu_2", "content": [{"type": "text", "text": "a"}, {"type": "image", "source": {}}]},
                    {"type": "tool_result", "tool_use_id": "toolu_3"},
                    {"type": "tool_result", "content": {"k": "v"}, "is_error": true},
                    {"type": "tool_result", "tool_use_id": "t5", "content": null},
                    {"type": "text", "text": "after results"},
                    {"type": "text"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "AAAA"}},
                    {"type": "image", "source": {"type": "url", "url": "https://example.com/a.png"}},
                    {"type": "image"},
                    {"type": "document", "source": {}},
                    {"text": "no type"}
                ]},
                {"role": "user", "content": [
                    {"type": "image", "source": {"media_type": "image/gif", "data": "R0lG"}}
                ]},
                {"role": "user", "content": [{"type": "text", "text": "single"}]}
            ]
        }),
        json!({
            "model": "gpt-4o",
            "messages": [{"role": "user", "content": "x"}],
            "tools": [
                {"type": "BatchTool", "name": "batch"},
                {"name": "no_schema"},
                {"name": "with_desc", "description": "d", "input_schema": {"type": "object", "properties": {"u": {"type": "string", "format": "uri"}, "l": {"type": "array", "items": {"type": "string", "format": "uri"}}}}},
                {"name": 5, "description": 7, "input_schema": {"properties": {"a": {}}}},
                {"type": "web_search_20250305", "name": "web_search", "max_uses": 3},
                {"input_schema": "not-an-object"}
            ],
            "tool_choice": {"type": "tool", "name": "with_desc", "disable_parallel_tool_use": true}
        }),
        json!({"messages": [], "tools": [{"type": "BatchTool"}], "tool_choice": "any"}),
        json!({"messages": [], "tools": "nope", "tool_choice": "auto"}),
        json!({"messages": [], "tool_choice": "none"}),
        json!({"messages": [], "tool_choice": "tool"}),
        json!({"messages": [], "tool_choice": "something"}),
        json!({"messages": [], "tool_choice": {"type": "any"}}),
        json!({"messages": [], "tool_choice": {"type": "auto"}}),
        json!({"messages": [], "tool_choice": {"type": "none"}}),
        json!({"messages": [], "tool_choice": {"type": "tool"}}),
        json!({"messages": [], "tool_choice": {"type": "mystery", "x": 1}}),
        json!({"messages": [], "tool_choice": {}}),
        json!({"messages": [], "tool_choice": 3}),
        json!({"messages": [], "tool_choice": null}),
    ]
}

#[test]
fn request_edge_cases_match_legacy() {
    for (i, input) in request_corpus().iter().enumerate() {
        assert_request_parity(&format!("request corpus #{i}"), input);
    }
}

fn response_corpus() -> Vec<Value> {
    vec![
        json!({}),
        json!({"choices": "x"}),
        json!({"choices": []}),
        json!({"choices": [{}]}),
        json!({"choices": [{"message": {}}]}),
        json!({
            "id": "chatcmpl-1", "model": "gpt-4o",
            "choices": [{"message": {"role": "assistant", "content": "Hello"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 100, "completion_tokens": 20, "prompt_tokens_details": {"cached_tokens": 30, "cache_write_tokens": 5}}
        }),
        json!({
            "id": 7, "model": null,
            "choices": [{"message": {
                "reasoning_content": "thinking...",
                "content": [
                    {"type": "text", "text": "a"},
                    {"type": "output_text", "text": "b"},
                    {"type": "text", "text": ""},
                    {"type": "refusal", "refusal": "no"},
                    {"type": "refusal"},
                    {"type": "image_url"}
                ],
                "refusal": "top-level refusal",
                "tool_calls": [
                    {"id": "call_1", "function": {"name": "f", "arguments": "{\"x\":1}"}},
                    {"id": "call_2", "function": {"name": "g", "arguments": "not json"}},
                    {"function": {}},
                    {}
                ],
                "function_call": {"name": "ignored"}
            }}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "cache_read_input_tokens": 0, "prompt_tokens_details": {"cached_tokens": 4}, "input_tokens_details": {"cache_write_tokens": 3}}
        }),
        json!({
            "choices": [{"message": {"content": "", "reasoning_content": "", "tool_calls": []}, "finish_reason": "length"}],
            "usage": null
        }),
        json!({
            "choices": [{"message": {"content": null, "function_call": {"id": "fc", "name": "legacy", "arguments": "{\"q\":2}"}}}]
        }),
        json!({
            "choices": [{"message": {"function_call": {"arguments": {"obj": true}}}, "finish_reason": "function_call"}]
        }),
        json!({
            "choices": [{"message": {"function_call": {"arguments": [1, 2]}}, "finish_reason": "content_filter"}]
        }),
        json!({
            "choices": [{"message": {"function_call": {"arguments": 5}}, "finish_reason": "weird"}]
        }),
        json!({"choices": [{"message": {"function_call": {}}, "finish_reason": 3}]}),
        json!({"choices": [{"message": {"content": "x"}, "finish_reason": "tool_calls"}], "usage": {"prompt_tokens": 3, "cache_creation_input_tokens": 10, "completion_tokens": 1}}),
        json!({"choices": [{"message": {"content": "x"}}], "usage": {"prompt_tokens": 5_000_000_000u64, "completion_tokens": 4_294_967_297u64, "cache_read_input_tokens": 5_000_000_000u64}}),
        json!({"choices": [{"message": {"content": "x"}}], "usage": {"prompt_tokens": "100", "completion_tokens": -1}}),
    ]
}

#[test]
fn response_corpus_matches_legacy() {
    for (i, input) in response_corpus().iter().enumerate() {
        assert_response_parity(&format!("response corpus #{i}"), input);
    }
}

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

fn stream_corpus() -> Vec<&'static str> {
    vec![
        // 文本 + usage 末尾 chunk + [DONE]
        concat!(
            "data: {\"id\":\"c1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"Hé\u{4f60}\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"id\":\"c1\",\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":7,\"prompt_tokens_details\":{\"cached_tokens\":20}}}\n\n",
            "data: [DONE]\n\n"
        ),
        // reasoning → text → reasoning → 工具；首 chunk 带 usage
        concat!(
            "event: ignored\r\ndata: {\"id\":\"c2\",\"model\":\"deepseek\",\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":3,\"cache_read_input_tokens\":2,\"cache_creation_input_tokens\":1},\"choices\":[{\"delta\":{\"reasoning_content\":\"\"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"think\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"text\",\"reasoning\":\"both\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning\":\"again\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"p\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"1}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        ),
        // 参数先于 id/name 到达、并行工具、晚到的 name、从未补齐的工具（late start 兜底）
        concat!(
            "data: {\"id\":\"c3\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"{\\\"a\\\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"function\":{\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_1\",\"function\":{\"name\":\"second\",\"arguments\":\":1}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":2,\"function\":{\"name\":\"nameless_id\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":3}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"late text\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n"
        ),
        // 重复 finish_reason（OpenRouter kimi），usage 后补；无 [DONE]
        concat!(
            "data: {\"id\":\"c4\",\"model\":\"kimi\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"t\",\"function\":{\"name\":\"n\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":null}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":2}}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3}}\n\n"
        ),
        // 两次 [DONE]、非法 JSON、注释行、多 data 行的块
        concat!(
            ": keep-alive\n\n",
            "data: not json\n\n",
            "data: {\"id\":\"c5\",\"choices\":[{\"delta\":{\"content\":\"a\"},\"finish_reason\":\"length\"}]}\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"b\"}}]}\n\n",
            "data: [DONE]\n\n",
            "data:[DONE]\n\n",
            "\n\n"
        ),
        // Copilot 无限空白：中止的工具仍分配索引
        concat!(
            "data: {\"id\":\"c6\",\"model\":\"copilot\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"w\",\"function\":{\"name\":\"ws\",\"arguments\":\"{\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"",
            "                                                                                                    ",
            "                                                                                                    ",
            "                                                                                                    ",
            "                                                                                                    ",
            "                                                                                                    ",
            "\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          \"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"x\",\"function\":{\"name\":\"y\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        ),
        // usage 字段为 null 的 chunk 整体解析失败（被忽略）、u32 溢出、未知 finish_reason
        concat!(
            "data: {\"id\":\"c7\",\"choices\":[{\"delta\":{\"content\":\"lost\"}}],\"usage\":{\"prompt_tokens\":null}}\n\n",
            "data: {\"id\":\"c7\",\"choices\":[{\"delta\":{\"content\":\"kept\"}}],\"usage\":{\"prompt_tokens\":5000000000}}\n\n",
            "data: {\"id\":\"c7b\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"x\"},\"finish_reason\":\"mystery\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":1,\"cache_read_input_tokens\":0,\"prompt_tokens_details\":{\"cached_tokens\":2,\"cache_write_tokens\":9}}}\n\n"
        ),
        // 没有 finish_reason 就结束：不补发 message_delta / message_stop
        concat!(
            "data: {\"id\":\"c8\",\"choices\":[{\"delta\":{\"content\":\"trunc\"}}]}\n\n",
            "data: {\"id\":\"c8\",\"choices\":[{\"delta\":{\"content\":\"ated\"}}]}"
        ),
        // 只有 [DONE]
        "data: [DONE]\n\n",
        "",
    ]
}

#[tokio::test]
async fn stream_corpus_matches_legacy() {
    for (i, input) in stream_corpus().into_iter().enumerate() {
        for size in [usize::MAX, 1, 3, 17] {
            for error_at_end in [false, true] {
                let legacy = collect(legacy_create_anthropic_sse_stream(stream::iter(chunked(
                    input,
                    size,
                    error_at_end,
                ))))
                .await;
                let canonical = collect(chat_stream_to_anthropic(stream::iter(chunked(
                    input,
                    size,
                    error_at_end,
                ))))
                .await;
                assert_eq!(
                    legacy, canonical,
                    "stream parity mismatch for corpus #{i} (chunk size {size}, error_at_end={error_at_end})"
                );
            }
        }
    }
}

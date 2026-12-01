//! Claude → Responses 桥接的输出快照（REF-13）。
//!
//! 旧的手写转换（`transform_responses` / `streaming_responses`，约 2,400 行）删除前，
//! 这里逐字节比较了它与规范化路径（`Anthropic.decode → canonical → Responses.encode`
//! 及反向）；两者一致时把输出记成快照（见 `snapshot.rs`）。唯一有意的差异是字符串
//! 形式的 `tool_choice: "any"`：旧路径原样转发（Responses 不接受），现在与对象形式一样
//! 映射成 `"required"`。流式比较逐 chunk 的输出：每条流整体输入一次，再按 1 / 3 / 17
//! 字节切块输入，并分别在末尾追加一次传输错误。

use super::{
    anthropic_request_to_responses, responses_response_to_anthropic, responses_stream_to_anthropic,
};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::reasoning_bridge::encode_openai_reasoning_item;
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

// ---------------------------------------------------------------------------
// 请求
// ---------------------------------------------------------------------------

const OPTIONS: [(Option<&str>, bool, bool); 6] = [
    (None, false, false),
    (Some("cache-key"), false, false),
    (None, true, false),
    (None, true, true),
    (Some("cache-key"), true, true),
    (None, false, true),
];

fn check_request(label: &str, input: &Value) {
    for (cache_key, oauth, fast) in OPTIONS {
        let canonical = outcome(anthropic_request_to_responses(
            input.clone(),
            cache_key,
            oauth,
            fast,
        ));
        super::snapshot::record(label, &canonical);
    }
}

fn openai_reasoning(text: &str, encrypted: bool) -> String {
    let mut item = json!({
        "type": "reasoning",
        "id": "rs_1",
        "summary": [{"type": "summary_text", "text": text}]
    });
    if encrypted {
        item["encrypted_content"] = json!("gAAAA-enc");
    }
    encode_openai_reasoning_item(&item).unwrap()
}

fn request_corpus() -> Vec<Value> {
    let signed = openai_reasoning("plan", true);
    let redacted = openai_reasoning("", true);
    let mut corpus = vec![
        json!({}),
        json!({"model": "gpt-5", "messages": []}),
        json!({"model": "gpt-5", "system": "", "messages": [{"role": "user", "content": "hi"}]}),
        json!({"model": "gpt-5", "system": {"text": "obj"}, "messages": [{"role": "user"}]}),
        json!({"model": "gpt-5", "system": [{"type": "text", "text": "x-anthropic-billing-header: cc_version=1\nkeep"}, {"type": "text", "text": ""}, {"text": "second"}, {"type": "image"}]}),
        json!({"model": "gpt-5", "system": "x-anthropic-billing-header: cc_version=1"}),
        // 采样参数、未知角色、非数组内容
        json!({"model": "gpt-4.1", "max_tokens": 100, "temperature": 0.2, "top_p": "x", "stream": true, "stop_sequences": ["a"], "include": ["file_search_call.results"],
        "messages": [
            {"role": "developer", "content": "dev"},
            {"role": "user", "content": null},
            {"role": "assistant", "content": 42},
            {"content": "no role"},
            {"role": "assistant", "content": "plain assistant"}
        ]}),
        // 推理强度
        json!({"model": "gpt-5", "thinking": {"type": "adaptive"}, "messages": [{"role": "user", "content": "x"}]}),
        json!({"model": "o3", "thinking": {"type": "enabled", "budget_tokens": 1000}}),
        json!({"model": "o3-mini", "thinking": {"type": "enabled", "budget_tokens": 8000}}),
        json!({"model": "GPT-5.4", "thinking": {"type": "enabled"}}),
        json!({"model": "gpt-4o", "thinking": {"type": "enabled", "budget_tokens": 20000}}),
        json!({"model": "gpt-5", "output_config": {"effort": "max"}, "thinking": {"type": "disabled"}}),
        json!({"model": "gpt-5", "output_config": {"effort": "weird"}, "thinking": {"type": "adaptive"}}),
        json!({"model": 7, "thinking": {"type": "adaptive"}}),
        // 工具与 tool_choice
        json!({"model": "gpt-5", "tools": [
            {"name": "a", "description": "d", "input_schema": {"type": "object", "properties": {"x": {"type": "string", "format": "uri"}}, "additionalProperties": false}},
            {"name": "b"},
            {"type": "BatchTool", "name": "batch"},
            {"description": 5, "input_schema": null},
            {"type": "web_search_20250305", "name": "web_search"}
        ], "tool_choice": {"type": "auto", "disable_parallel_tool_use": true}}),
        json!({"model": "gpt-5", "tools": [{"type": "BatchTool"}], "tool_choice": {"type": "tool", "name": "a"}}),
        json!({"model": "gpt-5", "tools": [], "tool_choice": {"type": "tool"}}),
        json!({"model": "gpt-5", "tool_choice": {"type": "any"}}),
        json!({"model": "gpt-5", "tool_choice": {"type": "none"}}),
        json!({"model": "gpt-5", "tool_choice": {"type": "mystery", "x": 1}}),
        json!({"model": "gpt-5", "tool_choice": {"name": "untyped"}}),
        json!({"model": "gpt-5", "tool_choice": "auto"}),
        json!({"model": "gpt-5", "tool_choice": "none"}),
        json!({"model": "gpt-5", "tool_choice": "tool"}),
        json!({"model": "gpt-5", "tool_choice": "required"}),
        json!({"model": "gpt-5", "tool_choice": 3}),
        json!({"model": "gpt-5", "tool_choice": null}),
        // 多模态与工具往返
        json!({"model": "gpt-5", "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": "look", "cache_control": {"type": "ephemeral"}},
                {"type": "text"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "AAAA"}},
                {"type": "image", "source": {"type": "base64", "data": "BBBB"}},
                {"type": "image", "source": {"data": "CCCC"}},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": ""}},
                {"type": "image", "source": {"type": "url", "url": "https://example.com/a.png"}},
                {"type": "image", "source": {"type": "url", "url": "ftp://example.com/a.png"}},
                {"type": "image", "source": {"type": "url"}},
                {"type": "image"},
                {"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": "PDF"}, "title": "Spec"},
                {"type": "document", "source": {"type": "base64", "data": "PDF2"}, "filename": "f.pdf"},
                {"type": "document", "source": {"type": "base64", "data": ""}},
                {"type": "document", "source": {"type": "url", "url": "https://example.com/d.pdf"}},
                {"type": "document", "source": {"type": "url", "url": "file:///etc/passwd"}},
                {"type": "document", "source": {"type": "text", "data": "plain"}},
                {"type": "document"},
                {"type": "search_result", "content": []}
            ]},
            {"role": "assistant", "content": [
                {"type": "text", "text": "calling"},
                {"type": "tool_use", "id": "toolu_1", "name": "get", "input": {"b": 1, "a": [2, {"d": 1, "c": 2}]}},
                {"type": "tool_use", "id": "toolu_2", "name": "none"},
                {"type": "tool_use"},
                {"type": "server_tool_use", "id": "srv", "name": "web_search", "input": {}},
                {"type": "text", "text": "after"}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "ok"},
                {"type": "tool_result", "tool_use_id": "toolu_2", "content": "bad", "is_error": true},
                {"type": "tool_result", "tool_use_id": "toolu_3", "is_error": true},
                {"type": "tool_result", "tool_use_id": "toolu_4"},
                {"type": "tool_result", "tool_use_id": "toolu_5", "content": null},
                {"type": "tool_result", "tool_use_id": "toolu_6", "content": {"k": "v"}},
                {"type": "tool_result", "content": [
                    {"type": "text", "text": "t"},
                    {"type": "text"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/gif", "data": "GIF"}},
                    {"type": "image", "source": {"type": "url", "url": "https://x/y.png"}},
                    {"type": "image", "source": {"type": "url", "url": "data:x"}},
                    {"type": "image", "source": {"type": "file", "file_id": "f"}},
                    {"type": "document", "source": {"type": "base64", "data": "D"}, "title": "T"},
                    {"type": "document", "source": {"type": "content"}},
                    {"type": "search_result", "b": 1, "a": 2},
                    "bare string"
                ], "is_error": false},
                {"type": "tool_result", "tool_use_id": "toolu_7", "content": [], "is_error": true},
                {"type": "text", "text": "continue"}
            ]}
        ]}),
        // 推理回放：已签名 / redacted / 其它 thinking；只有推理的 assistant 轮次被丢弃
        json!({"model": "gpt-5", "messages": [
            {"role": "user", "content": "q"},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "plan", "signature": signed},
                {"type": "text", "text": "answer"}
            ]},
            {"role": "assistant", "content": [
                {"type": "redacted_thinking", "data": redacted},
                {"type": "tool_use", "id": "t1", "name": "x", "input": {}}
            ]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "plan", "signature": signed}
            ]},
            {"role": "assistant", "content": [
                {"type": "text", "text": "before"},
                {"type": "thinking", "thinking": "plan", "signature": signed}
            ]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "native", "signature": "anthropic-sig"},
                {"type": "redacted_thinking", "data": "anthropic-data"},
                {"type": "thinking", "signature": signed},
                {"type": "redacted_thinking"},
                {"type": "text", "text": "native"}
            ]},
            {"role": "user", "content": [
                {"type": "thinking", "thinking": "plan", "signature": signed},
                {"type": "text", "text": "user-side reasoning is kept"}
            ]},
            {"role": "assistant", "content": [
                {"type": "redacted_thinking", "data": redacted},
                {"type": "redacted_thinking", "data": redacted}
            ]}
        ]}),
    ];
    corpus.extend(super::parity_tests::request_corpus());
    corpus.extend(super::gemini_parity_tests::request_corpus());
    corpus
}

#[test]
fn golden_request_fixtures_match_snapshot() {
    let _snapshot =
        super::snapshot::Guard::begin("responses__golden_request_fixtures_match_snapshot");
    for bridge in [
        "anthropic_to_responses",
        "anthropic_to_openai",
        "anthropic_to_gemini",
    ] {
        for (label, input) in golden_inputs(bridge) {
            check_request(&label, &input);
        }
    }
}

#[test]
fn request_corpus_matches_snapshot() {
    let _snapshot = super::snapshot::Guard::begin("responses__request_corpus_matches_snapshot");
    for (i, input) in request_corpus().iter().enumerate() {
        check_request(&format!("corpus #{i}"), input);
    }
}

// ---------------------------------------------------------------------------
// 非流式响应
// ---------------------------------------------------------------------------

fn check_response(label: &str, input: &Value) {
    let canonical = outcome(responses_response_to_anthropic(input.clone()));
    super::snapshot::record(label, &canonical);
}

fn reasoning_item(id: &str, text: &str, encrypted: Option<&str>) -> Value {
    let mut item = json!({
        "type": "reasoning",
        "id": id,
        "summary": if text.is_empty() { json!([]) } else { json!([{"type": "summary_text", "text": text}]) }
    });
    if let Some(enc) = encrypted {
        item["encrypted_content"] = json!(enc);
    }
    item
}

fn response_corpus() -> Vec<Value> {
    let mut corpus = vec![
        json!({}),
        json!({"output": "x"}),
        json!({"output": []}),
        json!({"status": "failed", "output": [], "error": {"message": "boom"}}),
        json!({"status": "failed", "output": []}),
        json!({"status": "cancelled", "message": "  "}),
        json!({"status": "completed", "error": "plain"}),
        json!({"status": "completed", "error": null, "output": []}),
        json!({"status": "in_progress", "error": {"message": ""}, "output": []}),
        json!({"id": "resp_1", "model": "gpt-5", "status": "completed", "output": [
            {"type": "message", "content": [
                {"type": "output_text", "text": "Hello"},
                {"type": "output_text", "text": ""},
                {"type": "refusal", "refusal": "no"},
                {"type": "refusal", "refusal": ""},
                {"type": "input_text", "text": "ignored"},
                {"type": "output_text"}
            ]},
            {"type": "message", "content": "not-array"},
            {"type": "message"},
            {"type": "web_search_call", "id": "ws"}
        ], "usage": {"input_tokens": 10, "output_tokens": 5, "input_tokens_details": {"cached_tokens": 0}}}),
        json!({"id": 5, "model": null, "status": "completed", "output": [
            {"type": "function_call", "call_id": "c1", "name": "get", "arguments": "{\"b\":1,\"a\":2}"},
            {"type": "function_call", "call_id": "c2", "name": "empty", "arguments": "  "},
            {"type": "function_call", "name": "noargs"},
            {"type": "function_call", "call_id": "c4", "name": "Read", "arguments": "{\"file_path\":\"a\",\"pages\":\"\"}"},
            {"type": "function_call", "call_id": "c5", "name": "Other", "arguments": "{\"pages\":\"\"}"}
        ], "usage": {"prompt_tokens": 100, "completion_tokens": 20, "prompt_tokens_details": {"cached_tokens": 40, "cache_write_tokens": 5}}}),
        json!({"status": "completed", "output": [{"type": "function_call", "call_id": "c", "name": "bad", "arguments": "{oops"}]}),
        json!({"status": "completed", "output": [{"type": "function_call", "call_id": "c", "name": "arr", "arguments": "[1]"}]}),
        json!({"status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"}, "output": [
            {"type": "message", "content": [{"type": "output_text", "text": "partial"}]},
            {"type": "function_call", "call_id": "c", "name": "bad", "arguments": "{oops"},
            {"type": "function_call", "call_id": "d", "name": "arr", "arguments": "[1]"},
            {"type": "function_call", "call_id": "e", "name": "Read", "arguments": "{\"pages\":\"\"}"}
        ]}),
        json!({"status": "incomplete", "incomplete_details": {"reason": "content_filter"}, "output": []}),
        json!({"status": "incomplete", "output": [{"type": "function_call", "call_id": "x", "name": "n", "arguments": "{}"}]}),
        json!({"status": "weird", "output": [{"type": "function_call", "call_id": "x", "name": "n", "arguments": "{}"}]}),
        json!({"output": [
            reasoning_item("rs_a", "think", None),
            reasoning_item("rs_b", "", None),
            reasoning_item("rs_c", "", Some("enc")),
            reasoning_item("rs_d", "summary", Some("enc")),
            reasoning_item("rs_e", "summary", Some("")),
            {"type": "reasoning", "summary": [{"type": "reasoning_text", "text": "a"}, {"type": "other", "text": "b"}, {"type": "summary_text", "text": "c"}]},
            {"type": "message", "content": [{"type": "output_text", "text": "done"}]}
        ], "status": "completed"}),
        // usage 的各种形态
        json!({"output": [], "usage": null}),
        json!({"output": [], "usage": {}}),
        json!({"output": [], "usage": "bad"}),
        json!({"output": [], "usage": {"input_tokens": 0, "output_tokens": 7}}),
        json!({"output": [], "usage": {"input_tokens": 5, "output_tokens": 0}}),
        json!({"output": [], "usage": {"input_tokens": "x", "prompt_tokens": 9, "output_tokens": null, "completion_tokens": 3}}),
        json!({"output": [], "usage": {"input_tokens": 50, "output_tokens": 1, "input_tokens_details": {"cached_tokens": 10, "cache_write_tokens": 5}, "prompt_tokens_details": {"cached_tokens": 99}}}),
        json!({"output": [], "usage": {"input_tokens": 50, "output_tokens": 1, "cache_read_input_tokens": 70, "cache_creation_input_tokens": null, "cache_creation": {"ephemeral_5m_input_tokens": 3}}}),
        json!({"output": [], "usage": {"input_tokens": 50, "cache_read_input_tokens": "x", "cache_creation_input_tokens": 4}}),
        json!({"output": [], "usage": {"prompt_tokens_details": {"cache_write_tokens": 3}}}),
    ];
    // Codex 桥接产出的真实 Responses 响应
    for context in super::codex_parity_tests::tool_contexts() {
        for chat in super::codex_parity_tests::chat_response_corpus() {
            if let Ok(response) = super::chat_response_to_responses(chat, &context) {
                corpus.push(response);
            }
        }
        for message in super::codex_parity_tests::anthropic_response_corpus() {
            if let Ok(response) = super::anthropic_response_to_responses(message, &context) {
                corpus.push(response);
            }
        }
    }
    corpus
}

#[test]
fn golden_response_fixtures_match_snapshot() {
    let _snapshot =
        super::snapshot::Guard::begin("responses__golden_response_fixtures_match_snapshot");
    for (label, input) in golden_inputs("responses_to_anthropic") {
        check_response(&label, &input);
    }
}

#[test]
fn response_corpus_matches_snapshot() {
    let _snapshot = super::snapshot::Guard::begin("responses__response_corpus_matches_snapshot");
    for (i, input) in response_corpus().iter().enumerate() {
        check_response(&format!("corpus #{i}"), input);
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

fn sse(event: &str, data: Value) -> String {
    format!("event: {event}\ndata: {data}\n\n")
}

fn bare(data: Value) -> String {
    format!("data: {data}\n\n")
}

fn created(id: &str) -> String {
    sse(
        "response.created",
        json!({"type": "response.created", "response": {"id": id, "model": "gpt-5", "status": "in_progress", "usage": null}}),
    )
}

fn completed(status: &str, usage: Value) -> String {
    sse(
        "response.completed",
        json!({"type": "response.completed", "response": {"id": "resp_1", "model": "gpt-5", "status": status, "usage": usage}}),
    )
}

async fn stream_corpus() -> Vec<String> {
    let encrypted = reasoning_item("rs_1", "deep", Some("gAAAA"));
    let mut corpus = vec![
        // 文本：content_part.added → delta → done
        [
            created("resp_1"),
            sse("response.output_item.added", json!({"item": {"type": "message", "id": "msg_1"}, "output_index": 0})),
            sse("response.content_part.added", json!({"item_id": "msg_1", "output_index": 0, "content_index": 0, "part": {"type": "output_text", "text": ""}})),
            sse("response.output_text.delta", json!({"item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "Hel"})),
            sse("response.output_text.delta", json!({"item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "lo"})),
            sse("response.output_text.done", json!({"item_id": "msg_1", "content_index": 0, "text": "Hello"})),
            sse("response.content_part.done", json!({"item_id": "msg_1"})),
            completed("completed", json!({"input_tokens": 12, "output_tokens": 3, "input_tokens_details": {"cached_tokens": 4}})),
        ]
        .concat(),
        // 推理（摘要 delta）+ 加密条目 + 工具调用 + 文本
        [
            created("resp_2"),
            sse("response.output_item.added", json!({"item": {"type": "reasoning", "id": "rs_1", "summary": []}, "output_index": 0})),
            sse("response.reasoning_summary_part.added", json!({"item_id": "rs_1"})),
            sse("response.reasoning_summary_text.delta", json!({"item_id": "rs_1", "delta": "de"})),
            sse("response.reasoning_summary_text.delta", json!({"item_id": "rs_1", "delta": "ep"})),
            sse("response.reasoning_summary_text.done", json!({"item_id": "rs_1", "text": "deep"})),
            sse("response.output_item.done", json!({"item": encrypted, "output_index": 0})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "get", "arguments": ""}, "output_index": 1})),
            sse("response.function_call_arguments.delta", json!({"item_id": "fc_1", "output_index": 1, "delta": "{\"a\":"})),
            sse("response.function_call_arguments.delta", json!({"item_id": "fc_1", "output_index": 1, "delta": "1}"})),
            sse("response.function_call_arguments.done", json!({"item_id": "fc_1", "output_index": 1, "arguments": "{\"a\":1}"})),
            sse("response.output_item.done", json!({"item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "get", "arguments": "{\"a\":1}"}, "output_index": 1})),
            completed("completed", json!({"input_tokens": 5, "output_tokens": 9})),
        ]
        .concat(),
        // Read 工具：参数在结束时整体清洗；只有 output_item.done 的工具
        [
            created("resp_3"),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "id": "fc_r", "call_id": "call_r", "name": "Read"}, "output_index": 0})),
            sse("response.function_call_arguments.delta", json!({"item_id": "fc_r", "delta": "{\"file_path\":\"a\","})),
            sse("response.function_call_arguments.delta", json!({"item_id": "fc_r", "delta": "\"pages\":\"\"}"})),
            sse("response.function_call_arguments.done", json!({"item_id": "fc_r"})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "id": "fc_s", "call_id": "call_s", "name": "Read"}, "output_index": 1})),
            sse("response.output_item.done", json!({"item": {"type": "function_call", "id": "fc_s", "call_id": "call_s", "name": "Read", "arguments": "{\"pages\":\"\",\"x\":1}"}, "output_index": 1})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "id": "fc_t", "call_id": "call_t", "name": "Bash"}, "output_index": 2})),
            sse("response.function_call_arguments.done", json!({"item_id": "fc_t", "item": {"arguments": "{\"cmd\":\"ls\"}"}})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "id": "fc_u", "call_id": "call_u", "name": "Edit"}, "output_index": 3})),
            sse("response.output_item.done", json!({"item": {"type": "function_call", "id": "fc_u", "call_id": "call_u", "name": "Edit", "arguments": ""}, "output_index": 3})),
            completed("incomplete", json!({"output_tokens": 2})),
        ]
        .concat(),
        // 兼容网关：没有 event: 行、没有条目 id、只有 output_index、旧推理事件
        [
            bare(json!({"type": "response.created", "response": {"id": "gw", "model": "m"}})),
            bare(json!({"type": "response.reasoning.delta", "delta": "legacy "})),
            bare(json!({"type": "response.reasoning.delta", "text": "alias"})),
            bare(json!({"type": "response.reasoning.done"})),
            bare(json!({"type": "response.output_text.delta", "delta": "no ids"})),
            bare(json!({"type": "response.output_text.delta", "output_index": 1, "content_index": 0, "delta": "keyed"})),
            bare(json!({"type": "response.refusal.delta", "delta": "refuse"})),
            bare(json!({"type": "response.refusal.done"})),
            bare(json!({"type": "response.function_call_arguments.delta", "call_id": "late", "name": "late_tool", "delta": "{}"})),
            bare(json!({"type": "response.function_call_arguments.delta", "output_index": 5, "delta": "{\"k\":"})),
            bare(json!({"type": "response.function_call_arguments.done", "output_index": 5})),
            bare(json!({"type": "response.in_progress"})),
            bare(json!({"type": "response.unknown_future_event"})),
            "data: not json\n\n".to_string(),
            "event: \ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"empty event name\"}\n\n".to_string(),
            bare(json!({"type": "response.incomplete", "response": {"incomplete_details": {"reason": "max_output_tokens"}}})),
        ]
        .concat(),
        // 推理只有 done 事件（网关省略 delta）；output_item.done 补全文本
        [
            sse("response.output_item.added", json!({"item": {"type": "reasoning", "id": "rs_x"}})),
            sse("response.reasoning_text.done", json!({"item_id": "rs_x", "text": "full text"})),
            sse("response.reasoning_text.done", json!({"item_id": "rs_x", "text": "again"})),
            sse("response.output_item.done", json!({"item": reasoning_item("rs_x", "full text", None)})),
            sse("response.output_item.done", json!({"item": reasoning_item("rs_y", "summary only", Some("enc"))})),
            sse("response.output_item.done", json!({"item": reasoning_item("rs_z", "", Some("enc"))})),
            sse("response.output_item.done", json!({"output_index": 9})),
            sse("response.output_item.done", json!({"item": {"type": "message"}})),
            completed("completed", json!({"input_tokens": 1})),
        ]
        .concat(),
        // 文本之后开始工具调用：先关闭文本块
        [
            created("resp_4"),
            sse("response.content_part.added", json!({"output_index": 0, "content_index": 0, "part": {"type": "refusal"}})),
            sse("response.content_part.added", json!({"output_index": 0, "content_index": 0, "part": {"type": "output_text"}})),
            sse("response.content_part.added", json!({"part": {"type": "image"}})),
            sse("response.content_part.added", json!({"item_id": "m"})),
            sse("response.output_text.delta", json!({"output_index": 0, "content_index": 0, "delta": "a"})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "call_id": "c"}})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "call_id": "c", "name": "dup"}, "output_index": 3})),
            sse("response.output_item.added", json!({"item": {"type": "function_call", "call_id": "c", "name": "dup"}, "output_index": 3})),
            sse("response.function_call_arguments.delta", json!({"delta": "{}"})),
            sse("response.output_text.delta", json!({"delta": "b"})),
            sse("response.reasoning_summary_text.delta", json!({"item_id": "rs_n", "delta": "r"})),
            sse("response.output_text.delta", json!({"delta": "c"})),
            completed("completed", json!(null)),
        ]
        .concat(),
        // 失败与错误
        [created("f1"), sse("response.output_text.delta", json!({"delta": "x"})), sse("response.failed", json!({"response": {"error": {"message": "quota", "code": "rate_limit"}}})), sse("response.output_text.delta", json!({"delta": "late"}))].concat(),
        [sse("error", json!({"message": "bad request", "type": "invalid_request_error"}))].concat(),
        [sse("error", json!({"error": "  "}))].concat(),
        [sse("response.failed", json!({}))].concat(),
        [created("f2"), completed("failed", json!({}))].concat(),
        [created("f3"), sse("response.completed", json!({"response": {"status": "completed", "error": {"type": "server_error"}}}))].concat(),
        [created("f4"), sse("response.completed", json!({"response": {"status": "cancelled"}}))].concat(),
        // 截断：纯文本按 max_tokens 收尾；工具 / 推理截断报错；什么都没有也报错
        [created("t1"), sse("response.output_text.delta", json!({"delta": "partial"}))].concat(),
        sse("response.output_text.delta", json!({"delta": "no created"})),
        [created("t2"), sse("response.output_item.added", json!({"item": {"type": "function_call", "id": "f", "call_id": "c", "name": "n"}})), sse("response.function_call_arguments.delta", json!({"item_id": "f", "delta": "{\"a"}))].concat(),
        [created("t3"), sse("response.reasoning_summary_text.delta", json!({"item_id": "r", "delta": "thinking"}))].concat(),
        [created("t4"), sse("response.reasoning.delta", json!({"delta": "legacy"}))].concat(),
        created("t5"),
        String::new(),
        "\n\n  \n".to_string(),
        // 最后一块没有结尾空行；CRLF 分隔
        format!("{}event: response.completed\ndata: {}", created("nl"), json!({"response": {"status": "completed", "usage": {"input_tokens": 3}}})),
        "event: response.created\r\ndata: {\"response\":{\"id\":\"crlf\"}}\r\n\r\nevent: response.output_text.delta\r\ndata: {\"delta\":\"x\"}\r\n\r\nevent: response.completed\r\ndata: {\"response\":{\"status\":\"completed\"}}\r\n\r\n".to_string(),
        // 多行 data
        "event: response.output_text.delta\ndata: {\"delta\":\ndata: \"multi\"}\n\nevent: response.completed\ndata: {}\n\n".to_string(),
        // 上游无视 stream:true 直接返回 JSON
        serde_json::to_string_pretty(&json!({"id": "resp_json", "model": "gpt-5", "status": "completed", "output": [
            reasoning_item("rs_j", "why", Some("enc")),
            reasoning_item("rs_k", "", Some("enc")),
            reasoning_item("rs_l", "plain", None),
            {"type": "message", "content": [{"type": "output_text", "text": "a\n\nb"}]},
            {"type": "function_call", "call_id": "c", "name": "Read", "arguments": "{\"pages\":\"\",\"b\":1}"}
        ], "usage": {"input_tokens": 30, "output_tokens": 4, "input_tokens_details": {"cached_tokens": 10}}})).unwrap(),
        "\u{feff}  {\"status\": \"failed\", \"error\": {\"message\": \"json failure\"}}".to_string(),
        "{\"output\": [], \"status\": \"completed\"} trailing".to_string(),
        "[1, 2]".to_string(),
        format!("{}{}", completed("completed", json!({})), "{\"output\": [], \"status\": \"completed\"}"),
    ];
    // Codex 桥接产出的真实 Responses SSE
    corpus.extend(codex_generated_streams().await);
    corpus
}

async fn codex_generated_streams() -> Vec<String> {
    let context = super::codex_parity_tests::tool_contexts().pop().unwrap();
    let mut streams = Vec::new();
    for input in super::codex_parity_tests::chat_stream_corpus() {
        let chunks = collect(super::chat_stream_to_responses(
            stream::iter(chunked(input, usize::MAX, false)),
            context.clone(),
        ))
        .await;
        streams.push(chunks.concat());
    }
    for input in super::codex_parity_tests::anthropic_stream_corpus() {
        let chunks = collect(super::anthropic_stream_to_responses(
            stream::iter(chunked(&input, usize::MAX, false)),
            context.clone(),
        ))
        .await;
        streams.push(chunks.concat());
    }
    streams
}

#[tokio::test]
async fn stream_corpus_matches_snapshot() {
    let _snapshot = super::snapshot::Guard::begin("responses__stream_corpus_matches_snapshot");
    for (i, input) in stream_corpus().await.iter().enumerate() {
        for size in [usize::MAX, 1, 3, 17] {
            for error_at_end in [false, true] {
                let canonical = collect(responses_stream_to_anthropic(stream::iter(chunked(
                    input,
                    size,
                    error_at_end,
                ))))
                .await;
                super::snapshot::record(&format!("corpus #{i}"), &format!("{canonical:?}"));
            }
        }
    }
}

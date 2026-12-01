//! Gemini 桥接的输出快照（REF-13 PR 4）。
//!
//! 快照生成时旧实现（`transform_gemini` / `streaming_gemini` 里的手写转换）仍在，
//! 并且与 `Anthropic.decode → canonical → Gemini.encode` 及反向路径逐字节一致
//! （唯一的有意分歧：请求里的 Claude Code 计费头现在和其它桥接一样被剥掉）。
//! 合成的 `gemini_synth_*` id 每次随机，记录前替换成占位符；影子存储的内容也一起记录。

use crate::proxy::providers::gemini_shadow::GeminiShadowStore;
use crate::proxy::providers::gemini_shadow::GeminiToolCallMeta;
use crate::proxy::providers::streaming_gemini::create_anthropic_sse_stream_from_gemini;
use crate::proxy::providers::transform_gemini::{
    anthropic_to_gemini_with_shadow, extract_anthropic_tool_schema_hints,
    gemini_to_anthropic_with_shadow_and_hints, SYNTHESIZED_ID_PREFIX,
};
use bytes::Bytes;
use futures::stream::{self, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// 把 `gemini_synth_<32 hex>` 换成按出现顺序编号的占位符
fn normalise_synth_ids(text: &str) -> String {
    let mut out = String::new();
    let mut seen: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(SYNTHESIZED_ID_PREFIX) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + SYNTHESIZED_ID_PREFIX.len()..];
        let hex_len = after
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .count()
            .min(32);
        let id = after[..hex_len].to_string();
        let n = match seen.iter().position(|s| *s == id) {
            Some(n) => n,
            None => {
                seen.push(id);
                seen.len() - 1
            }
        };
        out.push_str(&format!("<synth{n}>"));
        rest = &after[hex_len..];
    }
    out.push_str(rest);
    out
}

fn outcome(result: Result<Value, crate::proxy::error::ProxyError>) -> String {
    normalise_synth_ids(&match result {
        Ok(v) => serde_json::to_string(&v).unwrap(),
        Err(e) => format!("error: {e}"),
    })
}

fn shadow_dump(store: &GeminiShadowStore) -> String {
    normalise_synth_ids(&format!("{:?}", store.get_session("p", "s")))
}

/// 一个带两轮历史的影子存储（两条路径各一份，内容相同）
fn seeded_store() -> GeminiShadowStore {
    let store = GeminiShadowStore::with_limits(8, 8);
    store.record_assistant_turn(
        "p",
        "s",
        json!({"role": "model", "parts": [
            {"text": "looking", "thoughtSignature": "sig-text"},
            {"functionCall": {"id": "call_1", "name": "server_a:search", "args": {"q": "a"}}, "thoughtSignature": "sig-1"}
        ]}),
        vec![GeminiToolCallMeta::new(
            Some("call_1"),
            "server_a:search",
            json!({"q": "a"}),
            Some("sig-1"),
        )],
    );
    store.record_assistant_turn(
        "p",
        "s",
        json!({"parts": [
            {"functionCall": {"id": format!("{SYNTHESIZED_ID_PREFIX}0123456789abcdef0123456789abcdef"), "name": "read", "args": {}}}
        ]}),
        vec![GeminiToolCallMeta::new(
            Some(format!("{SYNTHESIZED_ID_PREFIX}0123456789abcdef0123456789abcdef")),
            "read",
            json!({}),
            None::<String>,
        )],
    );
    store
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

pub(super) fn request_corpus() -> Vec<Value> {
    let synth = format!("{SYNTHESIZED_ID_PREFIX}fedcba9876543210fedcba9876543210");
    vec![
        json!({"model": "gemini-2.5-pro", "max_tokens": 64, "temperature": 0.2, "top_p": 0.9, "stop_sequences": ["X"],
        "system": [{"type": "text", "text": "A"}, {"type": "text", "text": ""}, {"text": "B"}],
        "messages": [
            {"role": "system", "content": "sys msg"},
            {"role": "system", "content": [{"type": "text", "text": "sys block"}]},
            {"role": "user", "content": "hi"},
            {"role": "user", "content": ""},
            {"role": "user"},
            {"content": [{"type": "text", "text": "no role"}]}
        ]}),
        json!({"messages": [{"role": "user", "content": [
            {"type": "text", "text": "look"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "AAA"}},
            {"type": "image", "source": {"type": "base64"}},
            {"type": "document", "source": {"type": "base64", "data": "PDF"}},
            {"type": "document", "source": {"type": "base64", "media_type": "text/plain", "data": "TXT"}},
            {"type": "thinking", "thinking": "x", "signature": "y"},
            {"type": "redacted_thinking", "data": "z"},
            {"type": "server_tool_use", "id": "s", "name": "web"},
            {"type": "mystery"}
        ]}]}),
        json!({"messages": [{"role": "user", "content": [{"type": "image", "source": {"type": "url", "url": "https://x/y.png"}}]}]}),
        json!({"messages": [{"role": "user", "content": [{"type": "document"}]}]}),
        json!({"messages": [{"role": "user", "content": [{"type": "document", "source": {"type": "url", "url": "https://x"}}]}]}),
        json!({"messages": [{"role": "user", "content": [{"type": "tool_use", "id": "t", "name": "n", "input": {}}]}]}),
        json!({"messages": [{"role": "user", "content": 42}]}),
        json!({"system": {"text": "bad"}, "messages": []}),
        json!({"messages": [{"role": "system", "content": 7}]}),
        // tools / tool_choice
        json!({"messages": [{"role": "user", "content": "x"}],
               "tools": [
                   {"name": "a", "description": "d", "input_schema": {"type": "object", "properties": {"p": {"type": "string"}}, "required": ["p"]}},
                   {"type": "BatchTool", "name": "batch"},
                   {"name": "b"},
                   {"name": "c", "description": 5, "input_schema": {"type": "object", "properties": {"x": {"anyOf": [{"type": "string"}, {"type": "null"}]}}}}
               ],
               "tool_choice": {"type": "tool", "name": "a"}}),
        json!({"messages": [], "tools": [{"type": "BatchTool", "name": "only"}], "tool_choice": "auto"}),
        json!({"messages": [], "tool_choice": "none"}),
        json!({"messages": [], "tool_choice": {"type": "any"}}),
        json!({"messages": [], "tool_choice": {"type": "auto", "disable_parallel_tool_use": true}}),
        json!({"messages": [], "tool_choice": {"type": "none"}}),
        json!({"messages": [], "tool_choice": {"type": "weird"}}),
        json!({"messages": [], "tool_choice": {"name": "x"}}),
        json!({"messages": [], "tool_choice": "required"}),
        json!({"messages": [], "tool_choice": 3}),
        json!({"messages": [], "tool_choice": null}),
        // 工具调用历史：真实 id、合成 id、缺 id、跨消息解析、同消息兜底
        json!({"messages": [
            {"role": "user", "content": "go"},
            {"role": "assistant", "content": [
                {"type": "text", "text": "calling"},
                {"type": "tool_use", "id": "call_1", "name": "server_a:search", "input": {"q": "a"}},
                {"type": "tool_use", "id": synth, "name": "read", "input": {"p": 1}},
                {"type": "tool_use", "id": "", "name": "noid"},
                {"type": "thinking", "thinking": "hidden"}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "call_1", "content": "found"},
                {"type": "tool_result", "tool_use_id": synth, "content": [{"type": "text", "text": "l1"}, {"type": "text", "text": "l2"}, {"type": "image", "source": {}}]},
                {"type": "tool_result", "tool_use_id": "call_1", "content": [{"type": "image", "source": {"type": "base64", "data": "I"}}]},
                {"type": "tool_result", "tool_use_id": "call_1", "content": {"k": "v"}, "is_error": true},
                {"type": "tool_result", "tool_use_id": "call_1"}
            ]},
            {"role": "assistant", "content": "plain answer"},
            {"role": "user", "content": [
                {"type": "tool_use", "id": "inline", "name": "inline_tool"}
            ]}
        ]}),
        json!({"messages": [
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "unknown", "content": "?"}
            ]}
        ]}),
        json!({"messages": [
            {"role": "assistant", "content": [{"type": "tool_use", "id": "a1", "name": "server_b:search", "input": {}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "a1", "content": "r"}]},
            {"role": "assistant", "content": [{"type": "tool_use", "name": "read", "input": {}}]},
            {"role": "assistant", "content": [{"type": "text", "text": "third"}]}
        ]}),
        json!({"system": "x-anthropic-billing-header: cc_version=1.0; cc_entrypoint=cli;\nYou are Claude Code.", "messages": [{"role": "user", "content": "hi"}]}),
    ]
}

fn record_request(label: &str, input: &Value) {
    let canonical = outcome(anthropic_to_gemini_with_shadow(
        input.clone(),
        None,
        None,
        None,
    ));
    super::snapshot::record(label, &format!("{canonical:?}"));

    let canonical_store = seeded_store();
    let canonical = outcome(anthropic_to_gemini_with_shadow(
        input.clone(),
        Some(&canonical_store),
        Some("p"),
        Some("s"),
    ));
    super::snapshot::record(label, &format!("{canonical:?}"));
}

#[test]
fn gemini_request_corpus_matches_snapshot() {
    let _snapshot = super::snapshot::Guard::begin("gemini__gemini_request_corpus_matches_snapshot");
    let goldens = golden_inputs("anthropic_to_gemini");
    assert!(
        goldens.len() >= 5,
        "INFRA-09 Claude→Gemini fixtures missing"
    );
    for (label, input) in goldens {
        record_request(&label, &input);
    }
    for (i, input) in request_corpus().iter().enumerate() {
        record_request(&format!("request corpus #{i}"), input);
    }
}

pub(super) fn response_corpus() -> Vec<Value> {
    vec![
        json!({"responseId": "r1", "modelVersion": "gemini-2.5-pro",
               "candidates": [{"content": {"role": "model", "parts": [
                   {"text": "thinking", "thought": true},
                   {"text": "Hello"},
                   {"text": ""},
                   {"functionCall": {"id": "fc1", "name": "search", "args": {"query": "x"}}, "thoughtSignature": "sig"},
                   {"functionCall": {"name": "search", "args": {"query": "y"}}},
                   {"functionCall": {"id": "", "name": "read"}},
                   {"inlineData": {"mimeType": "image/png", "data": "x"}}
               ]}, "finishReason": "STOP"}],
               "usageMetadata": {"promptTokenCount": 100, "candidatesTokenCount": 20, "totalTokenCount": 130, "cachedContentTokenCount": 40}}),
        json!({"candidates": [{"content": {"parts": [{"text": "cut"}]}, "finishReason": "MAX_TOKENS"}]}),
        json!({"candidates": [{"content": {"parts": [{"functionCall": {"name": "x", "args": {}}}]}, "finishReason": "MALFORMED_FUNCTION_CALL"}]}),
        json!({"candidates": [{"finishReason": "SAFETY"}], "usageMetadata": {"promptTokenCount": 3}}),
        json!({"candidates": [{"content": {"role": "model"}}]}),
        json!({"promptFeedback": {"blockReason": "PROHIBITED_CONTENT"}, "responseId": "b", "usageMetadata": {"promptTokenCount": 5, "totalTokenCount": 5}}),
        json!({"candidates": []}),
        json!({}),
        // 参数整流：skill / parameters 嵌套 / 错放的键
        json!({"candidates": [{"content": {"parts": [
            {"functionCall": {"id": "s1", "name": "Skill", "args": {"name": "pdf"}}},
            {"functionCall": {"id": "s2", "name": "Bash", "args": {"parameters": {"command": ["ls"]}}}},
            {"functionCall": {"id": "s3", "name": "Read", "args": {"path": "/a"}}},
            {"functionCall": {"id": "s4", "name": "Wrap", "args": {"parameters": {"a": 1}}}}
        ]}, "finishReason": "STOP"}]}),
    ]
}

pub(super) fn hint_request() -> Value {
    json!({"tools": [
        {"name": "Skill", "input_schema": {"type": "object", "properties": {"skill": {}, "args": {}}, "required": ["skill"]}},
        {"name": "Bash", "input_schema": {"type": "object", "properties": {"command": {}}, "required": ["command"]}},
        {"name": "Read", "input_schema": {"type": "object", "properties": {"file_path": {}}, "required": ["file_path"]}},
        {"name": "Wrap", "input_schema": {"type": "object", "properties": {"parameters": {}}}}
    ]})
}

#[test]
fn gemini_response_corpus_matches_snapshot() {
    let _snapshot =
        super::snapshot::Guard::begin("gemini__gemini_response_corpus_matches_snapshot");
    let hints = extract_anthropic_tool_schema_hints(&hint_request());
    let goldens = golden_inputs("gemini_to_anthropic");
    assert!(
        goldens.len() >= 3,
        "INFRA-09 Gemini→Claude fixtures missing"
    );
    let inputs = goldens
        .into_iter()
        .map(|(_, v)| v)
        .chain(response_corpus())
        .enumerate();
    for (i, input) in inputs {
        for with_hints in [false, true] {
            let hints = with_hints.then_some(&hints);
            let canonical_store = seeded_store();
            let canonical = outcome(gemini_to_anthropic_with_shadow_and_hints(
                input.clone(),
                Some(&canonical_store),
                Some("p"),
                Some("s"),
                hints,
            ));
            super::snapshot::record(&format!("#{i}"), &format!("{canonical:?}"));
            super::snapshot::record(&format!("#{i} shadow"), &shadow_dump(&canonical_store));
        }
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
        chunks.push(Ok(Bytes::from_static(b"data: {}\n\n")));
    }
    chunks
}

async fn collect(
    chunks: impl futures::Stream<Item = Result<Bytes, std::io::Error>>,
) -> Vec<String> {
    chunks
        .map(|c| match c {
            Ok(bytes) => normalise_synth_ids(std::str::from_utf8(&bytes).unwrap()),
            Err(e) => format!("ERR {e}"),
        })
        .collect()
        .await
}

pub(super) fn stream_corpus() -> Vec<&'static str> {
    vec![
        // 累计文本快照 + usage + 结束原因
        concat!(
            "data: {\"responseId\":\"r1\",\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":10}}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hello\"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hello wörld\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":10,\"totalTokenCount\":25,\"cachedContentTokenCount\":4}}\n\n"
        ),
        // 增量（非累计）文本 + thought 部分 + 文本签名
        concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"plan\",\"thought\":true},{\"text\":\"A\"}]}}]}\r\n\r\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"B\",\"thoughtSignature\":\"ts\"}]}}]}\n\n",
            "event: ignored\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"\"}]},\"finishReason\":\"MAX_TOKENS\"}]}\n\n"
        ),
        // 并行无 id 调用、合成 id 升级为真实 id、签名保留、参数整流
        concat!(
            "data: {\"responseId\":\"r3\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"Read\",\"args\":{\"path\":\"/a\"}},\"thoughtSignature\":\"s1\"},{\"functionCall\":{\"name\":\"Read\",\"args\":{\"path\":\"/b\"}}}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"real\",\"name\":\"Read\",\"args\":{\"path\":\"/a\"}}},{\"functionCall\":{\"id\":\"\",\"name\":\"Read\",\"args\":{\"path\":\"/b\"}}},{\"functionCall\":{\"id\":\"third\",\"name\":\"Skill\",\"args\":{\"name\":\"pdf\"}}}]},\"finishReason\":\"STOP\"}]}\n\n"
        ),
        // 被安全策略拦截
        "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"},\"usageMetadata\":{\"promptTokenCount\":7,\"totalTokenCount\":7}}\n\n",
        // 非法 JSON、注释、空块、多 data 行、[DONE] 在末尾
        concat!(
            ": keep-alive\n\n",
            "data: not json\n\n",
            "\n\n",
            "data: {\"candidates\":[{\"content\":\n",
            "data: {\"parts\":[{\"text\":\"multi\"}]}}]}\n\n",
            "data: [DONE]\n\n"
        ),
        // 只有元数据、没有候选
        "data: {\"responseId\":\"meta\",\"modelVersion\":\"m\",\"usageMetadata\":{\"promptTokenCount\":3,\"totalTokenCount\":4}}\n\n",
        // 末尾没有空行的残留块被忽略
        concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"kept\"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"kept lost\"}]}}]}"
        ),
        // 文本 + 工具 + SAFETY 结束
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"x\"},{\"functionCall\":{\"id\":\"f\",\"name\":\"n\"}}]},\"finishReason\":\"RECITATION\"}]}\n\n",
        "",
    ]
}

#[tokio::test]
async fn gemini_stream_corpus_matches_snapshot() {
    let _snapshot = super::snapshot::Guard::begin("gemini__gemini_stream_corpus_matches_snapshot");
    let hints = extract_anthropic_tool_schema_hints(&hint_request());
    for (i, input) in stream_corpus().into_iter().enumerate() {
        for size in [usize::MAX, 1, 3, 17] {
            for error_at_end in [false, true] {
                for with_shadow in [false, true] {
                    let canonical_store = Arc::new(GeminiShadowStore::with_limits(4, 4));
                    let ids = |store: &Arc<GeminiShadowStore>| {
                        if with_shadow {
                            (
                                Some(store.clone()),
                                Some("p".to_string()),
                                Some("s".to_string()),
                            )
                        } else {
                            (None, None, None)
                        }
                    };
                    let (store, provider, session) = ids(&canonical_store);
                    let canonical = collect(create_anthropic_sse_stream_from_gemini(
                        stream::iter(chunked(input, size, error_at_end)),
                        store,
                        provider,
                        session,
                        Some(hints.clone()),
                    ))
                    .await;
                    super::snapshot::record(&format!("corpus #{i}"), &format!("{canonical:?}"));
                    super::snapshot::record(
                        &format!("corpus #{i} shadow"),
                        &shadow_dump(&canonical_store),
                    );
                }
            }
        }
    }
}

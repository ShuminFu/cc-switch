//! Generated differential corpus for every bridge pair (REF-04).
//!
//! `src-tauri/tests/fixtures/bridge/generated_corpus.jsonl` holds systematic,
//! GENERATED cases (see `generate_corpus.py` and the README there): content
//! block types × stop reasons × tools / no tools × streaming / non-streaming
//! for each format pair. Every case carries the output the legacy
//! implementation produced (`expected`).
//!
//! The test checks, for every case:
//! - the current pipeline reproduces `expected` byte for byte;
//! - for streaming pairs, the verbatim pre-refactor converter
//!   (`legacy_streams`, commit 683bebf3) also reproduces it, so the
//!   streaming rewrites are compared live against the old code;
//! - for the Anthropic ↔ OpenAI Chat pairs, the pre-IR transforms
//!   (`legacy_oracle`) reproduce it too.

use super::{legacy_oracle, legacy_streams};
use crate::proxy::providers::{
    gemini_shadow::{GeminiShadowStore, GeminiToolCallMeta},
    streaming, streaming_codex_anthropic, streaming_codex_chat, streaming_gemini,
    streaming_responses, transform, transform_codex_anthropic, transform_codex_chat,
    transform_gemini, transform_responses,
};
use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde_json::{json, Value};

const CORPUS_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/bridge/generated_corpus.jsonl"
);

/// SSE inputs are fed in small fixed-size chunks so event framing across
/// chunk boundaries is exercised too.
const CHUNK: usize = 41;

fn load() -> Vec<Value> {
    std::fs::read_to_string(CORPUS_PATH)
        .expect("read generated corpus")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("corpus line is JSON"))
        .collect()
}

fn render(result: Result<Value, crate::proxy::error::ProxyError>) -> Value {
    match result {
        Ok(value) => json!({ "ok": value }),
        // The variant prefix is localized (I18N-03) and the corpus was
        // recorded with the earlier bilingual prefix; the conversion detail is
        // what the corpus pins, so render the prefix in its recorded form.
        Err(crate::proxy::error::ProxyError::TransformError(detail)) => {
            json!({ "err": format!("Format conversion error (格式转换错误): {detail}") })
        }
        Err(crate::proxy::error::ProxyError::InvalidRequest(detail)) => {
            json!({ "err": format!("Invalid request (无效的请求): {detail}") })
        }
        Err(error) => json!({ "err": error.to_string() }),
    }
}

fn chunks(sse: &str) -> Vec<Result<Bytes, std::io::Error>> {
    sse.as_bytes()
        .chunks(CHUNK)
        .map(|c| Ok(Bytes::copy_from_slice(c)))
        .collect()
}

fn collect<S>(stream: S) -> Value
where
    S: Stream<Item = Result<Bytes, std::io::Error>>,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let out = runtime.block_on(async move {
        let mut out = String::new();
        futures::pin_mut!(stream);
        while let Some(item) = stream.next().await {
            match item {
                Ok(bytes) => out.push_str(&String::from_utf8_lossy(&bytes)),
                Err(error) => out.push_str(&format!("<stream error: {error}>")),
            }
        }
        out
    });
    json!({ "sse": out })
}

/// A shadow store holding `turns` (the corpus' JSON form of
/// `GeminiAssistantTurn`s) for provider `p`, session `s`.
fn shadow_store(turns: &Value) -> GeminiShadowStore {
    let store = GeminiShadowStore::with_limits(4, 16);
    for turn in turns.as_array().into_iter().flatten() {
        let tool_calls = turn["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|call| {
                GeminiToolCallMeta::new(
                    call["id"].as_str(),
                    call["name"].as_str().unwrap_or_default(),
                    call["args"].clone(),
                    call["thought_signature"].as_str(),
                )
            })
            .collect();
        store.record_assistant_turn("p", "s", turn["assistant_content"].clone(), tool_calls);
    }
    store
}

fn tool_context(request: &Value) -> transform_codex_chat::CodexToolContext {
    transform_codex_chat::build_codex_tool_context_from_request(request)
}

fn input_stream(sse: &str) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    futures::stream::iter(chunks(sse))
}

/// Run the current implementation of `kind` on `input`.
pub(super) fn current(kind: &str, input: &Value) -> Value {
    let body = input.clone();
    let text = input.as_str().unwrap_or_default();
    match kind {
        "a2o" => render(transform::anthropic_to_openai(body)),
        // Captured `openai_chat` requests for providers that keep
        // `reasoning_content` (bridge_capture): `{body, preserve_reasoning_content}`.
        "a2o_rc" => render(transform::anthropic_to_openai_with_reasoning_content(
            input["body"].clone(),
            input["preserve_reasoning_content"]
                .as_bool()
                .unwrap_or(false),
        )),
        "a2g" => render(transform_gemini::anthropic_to_gemini(body)),
        "o2a" => render(transform::openai_to_anthropic(body)),
        "c2r" => render(transform_codex_chat::chat_completion_to_response(body)),
        "r2a" => render(transform_responses::responses_to_anthropic(body)),
        "g2a" => render(transform_gemini::gemini_to_anthropic(body)),
        "a2r" => render(transform_codex_anthropic::anthropic_response_to_responses(
            body,
        )),
        "o2a_stream" => collect(streaming::create_anthropic_sse_stream(input_stream(text))),
        "r2a_stream" => collect(
            streaming_responses::create_anthropic_sse_stream_from_responses(input_stream(text)),
        ),
        "g2a_stream" => collect(streaming_gemini::create_anthropic_sse_stream_from_gemini(
            input_stream(text),
            None,
            None,
            None,
            None,
        )),
        "a2resp" => render(transform_responses::anthropic_to_responses(
            input["body"].clone(),
            input["cache_key"].as_str(),
            input["codex_oauth"].as_bool().unwrap_or(false),
            input["fast_mode"].as_bool().unwrap_or(false),
        )),
        "a2g_shadow" => {
            let store = shadow_store(&input["shadow"]);
            render(transform_gemini::anthropic_to_gemini_with_shadow(
                input["body"].clone(),
                Some(&store),
                Some("p"),
                Some("s"),
            ))
        }
        "resp2c" => {
            let config = serde_json::from_value::<crate::provider::CodexChatReasoningConfig>(
                input["reasoning"].clone(),
            )
            .ok();
            render(
                transform_codex_chat::responses_to_chat_completions_with_reasoning(
                    input["body"].clone(),
                    config.as_ref(),
                ),
            )
        }
        "resp2a" => render(transform_codex_anthropic::responses_request_to_anthropic(
            input["body"].clone(),
            input["default_max_tokens"].as_u64().unwrap_or(0),
        )),
        "c2r_ctx" => render(
            transform_codex_chat::chat_completion_to_response_with_context(
                input["body"].clone(),
                &tool_context(&input["request"]),
            ),
        ),
        "a2r_ctx" => render(
            transform_codex_anthropic::anthropic_response_to_responses_with_context(
                input["body"].clone(),
                &tool_context(&input["request"]),
            ),
        ),
        "c2r_stream" => collect(
            streaming_codex_chat::create_responses_sse_stream_from_chat_with_context(
                input_stream(input["sse"].as_str().unwrap_or_default()),
                tool_context(&input["request"]),
            ),
        ),
        "a2r_stream" => collect(
            streaming_codex_anthropic::create_responses_sse_stream_from_anthropic_with_context(
                input_stream(input["sse"].as_str().unwrap_or_default()),
                tool_context(&input["request"]),
            ),
        ),
        other => panic!("unknown corpus kind {other}"),
    }
}

/// Run an independent legacy oracle for `kind`, when there is one.
pub(super) fn legacy(kind: &str, input: &Value) -> Option<Value> {
    let text = input.as_str().unwrap_or_default();
    Some(match kind {
        "a2o" => render(legacy_oracle::anthropic_to_openai_with_reasoning_content(
            input.clone(),
            false,
        )),
        "o2a" => render(legacy_oracle::openai_to_anthropic(input.clone())),
        "o2a_stream" => collect(legacy_streams::chat::create_anthropic_sse_stream(
            input_stream(text),
        )),
        "r2a_stream" => collect(
            legacy_streams::responses::create_anthropic_sse_stream_from_responses(input_stream(
                text,
            )),
        ),
        "g2a_stream" => collect(
            legacy_streams::gemini::create_anthropic_sse_stream_from_gemini(
                input_stream(text),
                None,
                None,
                None,
                None,
            ),
        ),
        _ => return None,
    })
}

#[test]
fn generated_corpus_has_at_least_200_cases_covering_every_pair() {
    let cases = load();
    assert!(cases.len() >= 200, "only {} cases", cases.len());
    let mut per_kind = std::collections::BTreeMap::<String, usize>::new();
    for case in &cases {
        *per_kind
            .entry(case["kind"].as_str().unwrap().to_string())
            .or_default() += 1;
        assert!(
            !case["expected"].is_null(),
            "{} has no recorded output; see README",
            case["id"]
        );
    }
    for kind in [
        "a2o",
        "a2g",
        "o2a",
        "c2r",
        "r2a",
        "g2a",
        "a2r",
        "o2a_stream",
        "r2a_stream",
        "g2a_stream",
        "a2resp",
        "a2g_shadow",
        "resp2c",
        "resp2a",
        "c2r_ctx",
        "c2r_stream",
        "a2r_stream",
    ] {
        assert!(
            per_kind.get(kind).copied().unwrap_or(0) >= 20,
            "kind {kind}: {per_kind:?}"
        );
    }
    assert!(
        per_kind.get("a2r_ctx").copied().unwrap_or(0) >= 10,
        "{per_kind:?}"
    );
}

#[test]
fn generated_corpus_matches_recorded_legacy_output() {
    let mut diffs = Vec::new();
    for case in load() {
        let (id, kind) = (case["id"].as_str().unwrap(), case["kind"].as_str().unwrap());
        let expected = serde_json::to_string(&case["expected"]).unwrap();
        let actual = serde_json::to_string(&current(kind, &case["input"])).unwrap();
        if actual != expected {
            diffs.push(format!(
                "{id} (current)\n  expected: {expected}\n  actual:   {actual}"
            ));
        }
        if let Some(oracle) = legacy(kind, &case["input"]) {
            let oracle = serde_json::to_string(&oracle).unwrap();
            if oracle != expected {
                diffs.push(format!(
                    "{id} (legacy oracle)\n  expected: {expected}\n  oracle:   {oracle}"
                ));
            }
        }
    }
    assert!(
        diffs.is_empty(),
        "{} differential mismatches:\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}

/// Fill in the missing `expected` values from the legacy implementation (run
/// on the pre-refactor code; see the README next to the corpus). Cases that
/// already carry a recording keep it.
#[test]
#[ignore = "writes the fixture; run with BRIDGE_CORPUS_RECORD=1"]
fn record_generated_corpus() {
    if std::env::var("BRIDGE_CORPUS_RECORD").as_deref() != Ok("1") {
        return;
    }
    let mut out = String::new();
    for mut case in load() {
        if !case["expected"].is_null() {
            out.push_str(&serde_json::to_string(&case).unwrap());
            out.push('\n');
            continue;
        }
        let kind = case["kind"].as_str().unwrap().to_string();
        let first = legacy(&kind, &case["input"]).unwrap_or_else(|| current(&kind, &case["input"]));
        let second =
            legacy(&kind, &case["input"]).unwrap_or_else(|| current(&kind, &case["input"]));
        assert_eq!(first, second, "{} is not deterministic", case["id"]);
        case["expected"] = first;
        out.push_str(&serde_json::to_string(&case).unwrap());
        out.push('\n');
    }
    std::fs::write(CORPUS_PATH, out).expect("write corpus");
}

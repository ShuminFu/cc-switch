//! Streaming golden transcripts for every bridge stream converter (CCS-201).
//!
//! Each scenario feeds a recorded upstream SSE body (split into fixed-size
//! chunks to exercise the decoders) through a stream converter and snapshots
//! every emitted chunk byte-for-byte. Regenerate intentionally changed
//! snapshots with `UPDATE_GOLDEN=1 cargo test --lib golden_stream_tests`.

use super::golden_tests::assert_golden;
use super::providers::gemini_shadow::GeminiShadowStore;
use super::providers::streaming::create_anthropic_sse_stream;
use super::providers::streaming_codex_anthropic::create_responses_sse_stream_from_anthropic_with_context;
use super::providers::streaming_codex_chat::create_responses_sse_stream_from_chat_with_context;
use super::providers::streaming_gemini::create_anthropic_sse_stream_from_gemini;
use super::providers::streaming_responses::create_anthropic_sse_stream_from_responses;
use super::providers::transform_codex_anthropic::anthropic_sse_to_message_value;
use super::providers::transform_codex_chat::{
    build_codex_tool_context_from_request, CodexToolContext,
};
use super::providers::transform_gemini::extract_anthropic_tool_schema_hints;
use bytes::Bytes;
use futures::StreamExt;
use serde_json::{json, Map, Value};
use std::sync::Arc;

type Chunk = Result<Bytes, std::io::Error>;

/// Splits `body` into `size`-byte chunks (0 = one chunk); `fail` appends an
/// upstream I/O error after the body.
fn chunks(body: &str, size: usize, fail: bool) -> Vec<Chunk> {
    let bytes = body.as_bytes();
    let mut out: Vec<Chunk> = if size == 0 || bytes.is_empty() {
        vec![Ok(Bytes::copy_from_slice(bytes))]
    } else {
        bytes
            .chunks(size)
            .map(|c| Ok(Bytes::copy_from_slice(c)))
            .collect()
    };
    if fail {
        out.push(Err(std::io::Error::other("upstream reset")));
    }
    out
}

async fn collect<S>(stream: S) -> Vec<String>
where
    S: futures::Stream<Item = Chunk>,
{
    let mut stream = std::pin::pin!(stream);
    let mut out = Vec::new();
    while let Some(item) = stream.next().await {
        out.push(match item {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => format!("ERR: {e}"),
        });
    }
    out
}

/// Replaces random synthesized Gemini tool ids with stable placeholders
/// (numbered by first appearance across the whole transcript).
fn mask_synth_ids(chunks: Vec<String>) -> Vec<String> {
    let re = regex::Regex::new("gemini_synth_[0-9a-f]{32}").unwrap();
    let mut seen: Vec<String> = Vec::new();
    chunks
        .into_iter()
        .map(|text| {
            re.replace_all(&text, |caps: &regex::Captures| {
                let id = caps[0].to_string();
                let n = match seen.iter().position(|s| *s == id) {
                    Some(n) => n,
                    None => {
                        seen.push(id);
                        seen.len() - 1
                    }
                };
                format!("<synth{n}>")
            })
            .into_owned()
        })
        .collect()
}

/// `data: {json}\n\n` frames (Chat / Gemini style).
fn data_frames(events: &[Value]) -> String {
    events.iter().map(|e| format!("data: {e}\n\n")).collect()
}

/// `event: {type}\ndata: {json}\n\n` frames (Anthropic / Responses style).
fn named_frames(events: &[Value]) -> String {
    events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap_or("")))
        .collect()
}

fn snapshot(name: &str, scenarios: Vec<(&str, Vec<String>)>) {
    let mut map = Map::new();
    for (key, out) in scenarios {
        map.insert(key.to_string(), json!(out));
    }
    assert_golden(name, &Value::Object(map));
}

// ---------------------------------------------------------------------------
// Chat Completions SSE → Anthropic SSE (streaming.rs)
// ---------------------------------------------------------------------------

fn chat_full_stream() -> String {
    let mut body = String::from(": PROCESSING\n\n");
    body.push_str(&data_frames(&[
        json!({"id":"chatcmpl-1","model":"gpt-test","choices":[{"index":0,"delta":{"role":"assistant","reasoning_content":"Let me "}}],
               "usage":{"prompt_tokens":50,"completion_tokens":0,"prompt_tokens_details":{"cached_tokens":10}}}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"reasoning":"think."}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"content":"Hello "}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"content":""}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"content":"wörld 你好"}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"ci"}}]}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"get_weather","arguments":"ty\":"}}]}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"Paris\"}"}},{"index":1,"id":"call_b","function":{"name":"get_time","arguments":"{}"}}]}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{"tool_calls":[{"index":2,"function":{"arguments":"{\"x\":1}"}}]}}]}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],"usage":null}),
        json!({"id":"chatcmpl-1","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
        json!({"id":"chatcmpl-1","choices":[],"usage":{"prompt_tokens":50,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":10,"cache_write_tokens":5}}}),
    ]));
    body.push_str("data: [DONE]\n\n");
    body
}

#[tokio::test]
async fn golden_stream_chat_to_anthropic() {
    let run = |body: String, size: usize, fail: bool| async move {
        collect(create_anthropic_sse_stream(futures::stream::iter(chunks(
            &body, size, fail,
        ))))
        .await
    };

    let multiline = "data: {\"id\":\"c2\",\"model\":\"m\",\r\ndata: \"choices\":[{\"index\":0,\"delta\":{\"content\":\"multi\"}}]}\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":3,\"cache_read_input_tokens\":2}}\n\n".to_string();
    let no_done = data_frames(&[
        json!({"id":"c3","model":"m","choices":[{"index":0,"delta":{"content":"hi"}}]}),
        json!({"choices":[{"index":0,"delta":{},"finish_reason":"content_filter"}]}),
    ]);
    let truncated = data_frames(&[
        json!({"id":"c4","model":"m","choices":[{"index":0,"delta":{"content":"partial"}}]}),
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_t","function":{"name":"Bash","arguments":"{\"cmd\""}}]}}]}),
    ]);
    let whitespace = data_frames(&[
        json!({"id":"c5","model":"m","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_w","function":{"name":"Write","arguments":"{\"a\":"}}]}}]}),
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":" ".repeat(520)}}]}}]}),
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"1}"}}]}}]}),
        json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}),
    ]) + "data: [DONE]\n\n";
    let unknown_finish = data_frames(&[
        json!({"id":"c6","model":"m","choices":[{"index":0,"delta":{"content":"x"},"finish_reason":"weird"}],"usage":{"prompt_tokens":3,"completion_tokens":1,"cache_creation_input_tokens":1}}),
    ]) + "data: [DONE]\n\n";

    snapshot(
        "stream_chat_to_anthropic",
        vec![
            ("full_chunked", run(chat_full_stream(), 23, false).await),
            ("full_whole", run(chat_full_stream(), 0, false).await),
            ("multiline_crlf", run(multiline, 5, false).await),
            ("no_done", run(no_done, 0, false).await),
            ("truncated", run(truncated, 11, false).await),
            ("upstream_error", run(chat_full_stream(), 200, true).await),
            ("infinite_whitespace", run(whitespace, 64, false).await),
            ("unknown_finish", run(unknown_finish, 0, false).await),
            ("empty", run(String::new(), 0, false).await),
        ],
    );
}

// ---------------------------------------------------------------------------
// Responses SSE → Anthropic SSE (streaming_responses.rs)
// ---------------------------------------------------------------------------

fn responses_full_stream() -> String {
    let encrypted_item = json!({"id":"rs_1","type":"reasoning","summary":[{"type":"summary_text","text":"Plan."}],"encrypted_content":"enc123"});
    named_frames(&[
        json!({"type":"response.created","response":{"id":"resp_1","model":"gpt-test","usage":{"input_tokens":12,"input_tokens_details":{"cached_tokens":4}}}}),
        json!({"type":"response.in_progress","response":{"id":"resp_1"}}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"id":"rs_1","type":"reasoning","summary":[]}}),
        json!({"type":"response.reasoning_summary_part.added","item_id":"rs_1","output_index":0,"summary_index":0}),
        json!({"type":"response.reasoning_summary_text.delta","item_id":"rs_1","output_index":0,"delta":"Pl"}),
        json!({"type":"response.reasoning_summary_text.delta","item_id":"rs_1","output_index":0,"delta":"an."}),
        json!({"type":"response.reasoning_summary_text.done","item_id":"rs_1","output_index":0,"text":"Plan."}),
        json!({"type":"response.output_item.done","output_index":0,"item":encrypted_item}),
        json!({"type":"response.output_item.added","output_index":1,"item":{"id":"msg_1","type":"message","role":"assistant","content":[]}}),
        json!({"type":"response.content_part.added","item_id":"msg_1","output_index":1,"content_index":0,"part":{"type":"output_text","text":""}}),
        json!({"type":"response.output_text.delta","item_id":"msg_1","output_index":1,"content_index":0,"delta":"Hi "}),
        json!({"type":"response.output_text.delta","item_id":"msg_1","output_index":1,"content_index":0,"delta":"there 🌍"}),
        json!({"type":"response.output_text.done","item_id":"msg_1","output_index":1,"content_index":0,"text":"Hi there 🌍"}),
        json!({"type":"response.content_part.done","item_id":"msg_1","output_index":1,"content_index":0}),
        json!({"type":"response.output_item.added","output_index":2,"item":{"id":"fc_1","type":"function_call","call_id":"call_1","name":"get_weather","arguments":""}}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":2,"delta":"{\"city\":"}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","output_index":2,"delta":"\"Oslo\"}"}),
        json!({"type":"response.function_call_arguments.done","item_id":"fc_1","output_index":2,"arguments":"{\"city\":\"Oslo\"}"}),
        json!({"type":"response.output_item.done","output_index":2,"item":{"id":"fc_1","type":"function_call","call_id":"call_1","name":"get_weather","arguments":"{\"city\":\"Oslo\"}"}}),
        json!({"type":"response.output_item.added","output_index":3,"item":{"id":"fc_2","type":"function_call","call_id":"call_2","name":"Read","arguments":""}}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_2","output_index":3,"delta":"{\"file_path\":\"/a\",\"pages\":\"\"}"}),
        json!({"type":"response.output_item.done","output_index":3,"item":{"id":"fc_2","type":"function_call","call_id":"call_2","name":"Read","arguments":"{\"file_path\":\"/a\",\"pages\":\"\"}"}}),
        json!({"type":"response.completed","response":{"id":"resp_1","status":"completed","model":"gpt-test","usage":{"input_tokens":30,"output_tokens":9,"input_tokens_details":{"cached_tokens":4,"cache_write_tokens":2}}}}),
    ])
}

#[tokio::test]
async fn golden_stream_responses_to_anthropic() {
    let run = |body: String, size: usize, fail: bool| async move {
        collect(create_anthropic_sse_stream_from_responses(
            futures::stream::iter(chunks(&body, size, fail)),
        ))
        .await
    };

    // Gateway variant: no `event:` lines, args only on the done event,
    // refusal deltas, keyless legacy reasoning, incomplete terminal.
    let gateway = [
        json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"early"}),
        json!({"type":"response.reasoning.delta","delta":"legacy think"}),
        json!({"type":"response.reasoning.done"}),
        json!({"type":"response.refusal.delta","item_id":"m2","content_index":0,"delta":"I can't"}),
        json!({"type":"response.refusal.done","item_id":"m2","content_index":0}),
        json!({"type":"response.output_item.added","output_index":4,"item":{"type":"function_call","call_id":"call_x","name":"run"}}),
        json!({"type":"response.function_call_arguments.done","output_index":4,"arguments":"{\"a\":1}"}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_late","call_id":"call_late","name":"late","delta":"{}"}),
        json!({"type":"response.reasoning_text.done","item_id":"rs_9","text":"done-only reasoning"}),
        json!({"type":"response.output_item.added","output_index":6,"item":{"id":"rs_9","type":"reasoning"}}),
        json!({"type":"response.reasoning_text.done","item_id":"rs_9","text":"done-only reasoning"}),
        json!({"type":"response.output_item.done","output_index":6,"item":{"id":"rs_9","type":"reasoning","summary":[{"type":"summary_text","text":"done-only reasoning"}]}}),
        json!({"type":"response.output_item.done","output_index":7,"item":{"id":"rs_10","type":"reasoning","summary":[],"encrypted_content":"opaque"}}),
        json!({"type":"response.output_item.done","output_index":8,"item":{"id":"rs_11","type":"reasoning","summary":[{"type":"summary_text","text":"late full"}],"encrypted_content":"opaque2"}}),
        json!({"type":"response.incomplete","response":{"id":"resp_2","model":"m","incomplete_details":{"reason":"content_filter"},"usage":{"prompt_tokens":5,"completion_tokens":2,"cache_read_input_tokens":1,"cache_creation":{"ephemeral_5m_input_tokens":1}}}}),
        json!({"type":"response.output_text.delta","delta":"ignored after terminal"}),
    ]
    .iter()
    .map(|e| format!("data: {e}\n\n"))
    .collect::<String>();

    let failed = named_frames(&[
        json!({"type":"response.created","response":{"id":"resp_3","model":"m"}}),
        json!({"type":"response.failed","response":{"id":"resp_3","status":"failed","error":{"code":"rate_limit","message":"slow down"}}}),
    ]);
    let error_event = named_frames(&[json!({"type":"error","message":"bad things"})]);
    let completed_failed = named_frames(&[
        json!({"type":"response.completed","response":{"id":"resp_4","status":"cancelled"}}),
    ]);
    let completed_bare = named_frames(&[
        json!({"type":"response.completed","response":{"id":"resp_5","model":"m","status":"incomplete","usage":{}}}),
    ]);
    let truncated_text = named_frames(&[
        json!({"type":"response.created","response":{"id":"resp_6","model":"m"}}),
        json!({"type":"response.output_text.delta","item_id":"msg","content_index":0,"delta":"cut"}),
    ]);
    let truncated_tool = named_frames(&[
        json!({"type":"response.output_item.added","output_index":0,"item":{"id":"fc","type":"function_call","call_id":"c","name":"n"}}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc","delta":"{\"a\""}),
    ]);
    let no_trailing = named_frames(&[
        json!({"type":"response.created","response":{"id":"resp_7","model":"m"}}),
        json!({"type":"response.output_text.delta","item_id":"msg","content_index":0,"delta":"x"}),
    ]) + "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_7\",\"status\":\"completed\",\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}";
    let json_body = serde_json::to_string_pretty(&json!({
        "id":"resp_8","object":"response","status":"completed","model":"m",
        "output":[
            {"type":"reasoning","id":"rs","summary":[{"type":"summary_text","text":"why"}],"encrypted_content":"e"},
            {"type":"reasoning","id":"rs2","summary":[{"type":"summary_text","text":"plain"}]},
            {"type":"message","id":"msg","content":[{"type":"output_text","text":"Answer"},{"type":"refusal","refusal":"no"}]},
            {"type":"function_call","call_id":"call","name":"f","arguments":"{\"k\":\"v\"}"}
        ],
        "usage":{"input_tokens":10,"output_tokens":4,"input_tokens_details":{"cached_tokens":3}}
    }))
    .unwrap()
    .replace('\n', "\n\n");
    let invalid_json = "{\"id\": \"resp_9\", \"output\": [".to_string();
    let failed_json =
        json!({"id":"r","status":"failed","error":{"message":"nope"},"output":[]}).to_string();

    snapshot(
        "stream_responses_to_anthropic",
        vec![
            (
                "full_chunked",
                run(responses_full_stream(), 29, false).await,
            ),
            ("full_whole", run(responses_full_stream(), 0, false).await),
            ("gateway", run(gateway, 17, false).await),
            ("failed", run(failed, 0, false).await),
            ("error_event", run(error_event, 0, false).await),
            (
                "completed_failed_status",
                run(completed_failed, 0, false).await,
            ),
            ("completed_bare", run(completed_bare, 0, false).await),
            ("truncated_text", run(truncated_text, 0, false).await),
            ("truncated_tool", run(truncated_tool, 0, false).await),
            ("no_trailing_blank_line", run(no_trailing, 13, false).await),
            ("json_body", run(json_body, 41, false).await),
            ("invalid_json_body", run(invalid_json, 0, false).await),
            ("failed_json_body", run(failed_json, 0, false).await),
            (
                "upstream_error",
                run(responses_full_stream(), 300, true).await,
            ),
            ("empty", run(String::new(), 0, false).await),
        ],
    );
}

// ---------------------------------------------------------------------------
// Gemini SSE → Anthropic SSE (streaming_gemini.rs)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn golden_stream_gemini_to_anthropic() {
    let run = |body: String, size: usize, fail: bool| async move {
        let store = Arc::new(GeminiShadowStore::new());
        let hints = extract_anthropic_tool_schema_hints(&json!({"tools":[
            {"name":"Skill","input_schema":{"type":"object","properties":{"skill":{"type":"string"}},"required":["skill"]}}
        ]}));
        let mut out = collect(create_anthropic_sse_stream_from_gemini(
            futures::stream::iter(chunks(&body, size, fail)),
            Some(store.clone()),
            Some("prov".to_string()),
            Some("sess".to_string()),
            Some(hints),
        ))
        .await;
        out.push(format!(
            "SHADOW: {}",
            store
                .latest_assistant_content("prov", "sess")
                .map(|v| v.to_string())
                .unwrap_or_default()
        ));
        mask_synth_ids(out)
    };

    let cumulative = data_frames(&[
        json!({"responseId":"r1","modelVersion":"gemini-test","candidates":[{"content":{"role":"model","parts":[{"text":"thinking","thought":true},{"text":"Hel"}]}}],"usageMetadata":{"promptTokenCount":9}}),
        json!({"candidates":[{"content":{"parts":[{"text":"Hello","thoughtSignature":"sig-text"}]}}]}),
        json!({"candidates":[{"content":{"parts":[{"text":"Hello"},{"functionCall":{"name":"get_weather","args":{"city":"Lima"}},"thoughtSignature":"sig-1"},{"functionCall":{"name":"get_weather","args":{"city":"Quito"}}}]}}]}),
        json!({"candidates":[{"content":{"parts":[{"text":"Hello"},{"functionCall":{"id":"real-1","name":"get_weather","args":{"city":"Lima"}}},{"functionCall":{"id":"","name":"get_weather","args":{"city":"Quito"}}},{"functionCall":{"name":"Skill","args":{"name":"pdf"}}}]},"finishReason":"STOP"}],
               "usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":8,"totalTokenCount":30,"cachedContentTokenCount":5}}),
    ]) + "data: [DONE]\n\n";
    let deltas = data_frames(&[
        json!({"responseId":"r2","modelVersion":"g","candidates":[{"content":{"parts":[{"text":"abc"}]}}]}),
        json!({"candidates":[{"content":{"parts":[{"text":"xyz"}]},"finishReason":"MAX_TOKENS"}],"usageMetadata":{"promptTokenCount":3,"totalTokenCount":5}}),
    ]);
    let blocked = data_frames(&[
        json!({"responseId":"r3","modelVersion":"g","promptFeedback":{"blockReason":"SAFETY"},"usageMetadata":{"promptTokenCount":4,"totalTokenCount":4}}),
    ]);
    let safety = data_frames(&[
        json!({"responseId":"r4","candidates":[{"content":{"parts":[{"text":"partial"}]},"finishReason":"SAFETY"}]}),
    ]);
    let multiline = "data: {\"responseId\":\"r5\",\ndata: \"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ml\"}]},\"finishReason\":\"OTHER\"}]}\n\ndata: not json\n\n".to_string();

    snapshot(
        "stream_gemini_to_anthropic",
        vec![
            (
                "cumulative_chunked",
                run(cumulative.clone(), 19, false).await,
            ),
            ("cumulative_whole", run(cumulative.clone(), 0, false).await),
            ("deltas", run(deltas, 0, false).await),
            ("blocked", run(blocked, 0, false).await),
            ("safety", run(safety, 0, false).await),
            ("multiline_unknown_reason", run(multiline, 7, false).await),
            ("upstream_error", run(cumulative, 150, true).await),
            ("empty", run(String::new(), 0, false).await),
        ],
    );
}

// ---------------------------------------------------------------------------
// Chat Completions SSE → Responses SSE (streaming_codex_chat.rs)
// ---------------------------------------------------------------------------

fn codex_tool_context() -> CodexToolContext {
    build_codex_tool_context_from_request(&json!({
        "tools": [
            {"type":"function","name":"shell","parameters":{"type":"object","properties":{"cmd":{"type":"string"}}}},
            {"type":"custom","name":"apply_patch","description":"patch"},
            {"type":"tool_search"},
            {"type":"namespace","name":"mcp","tools":[{"type":"function","name":"lookup","parameters":{"type":"object"}}]}
        ]
    }))
}

#[tokio::test]
async fn golden_stream_chat_to_responses() {
    let run = |body: String, size: usize, fail: bool| async move {
        collect(create_responses_sse_stream_from_chat_with_context(
            futures::stream::iter(chunks(&body, size, fail)),
            codex_tool_context(),
        ))
        .await
    };

    let full = data_frames(&[
        json!({"id":"chatcmpl-9","model":"gpt-test","created":1700,"choices":[{"index":0,"delta":{"role":"assistant","reasoning_content":"step one"}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{"content":"Answer "}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"call_s","function":{"name":"tool_search","arguments":"{\"query\":\"x\"}"}}]}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"cmd\":"}}]}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{"reasoning":"more thought"}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_sh","function":{"name":"shell","arguments":"\"ls\"}"}}]}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{"tool_calls":[{"index":2,"id":"call_p","function":{"name":"apply_patch","arguments":"{\"input\":\"*** Begin\"}"}},{"index":3,"id":"call_m","function":{"name":"mcp__lookup","arguments":"{}"}},{"index":4,"function":{"arguments":"{}"}}]}}]}),
        json!({"id":"chatcmpl-9","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}),
        json!({"id":"chatcmpl-9","choices":[],"usage":{"prompt_tokens":40,"completion_tokens":10,"total_tokens":50,"prompt_tokens_details":{"cached_tokens":8},"completion_tokens_details":{"reasoning_tokens":3}}}),
    ]) + "data: [DONE]\n\n";
    let think = data_frames(&[
        json!({"id":"c2","model":"m","choices":[{"index":0,"delta":{"content":"  <thi"}}]}),
        json!({"choices":[{"index":0,"delta":{"content":"nk>inner reasoning</th"}}]}),
        json!({"choices":[{"index":0,"delta":{"content":"ink>visible"}}]}),
        json!({"choices":[{"index":0,"delta":{"content":" tail"},"finish_reason":"length"}]}),
    ]) + "data: [DONE]\n\n";
    let think_unclosed = data_frames(&[
        json!({"id":"c3","model":"m","choices":[{"index":0,"delta":{"content":"<think>never closed"}}]}),
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"shell","arguments":"{}"}}]}}]}),
    ]);
    let plain_prefix = data_frames(&[
        json!({"id":"c4","model":"m","choices":[{"index":0,"delta":{"content":"<"}}]}),
        json!({"choices":[{"index":0,"delta":{"content":"b>bold"}}]}),
        json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
    ]);
    let error_chunk = data_frames(&[
        json!({"id":"c5","model":"m","choices":[{"index":0,"delta":{"content":"x"}}]}),
        json!({"error":{"message":"quota exceeded","code":"quota"}}),
    ]);
    let error_event = "event: error\ndata: {\"detail\":\"boom\"}\n\n".to_string();
    let empty_truncated = data_frames(&[json!({"id":"c6","model":"m","choices":[]})]);

    snapshot(
        "stream_chat_to_responses",
        vec![
            ("full_chunked", run(full.clone(), 31, false).await),
            ("full_whole", run(full.clone(), 0, false).await),
            ("inline_think", run(think, 3, false).await),
            (
                "think_unclosed_truncated",
                run(think_unclosed, 0, false).await,
            ),
            ("plain_angle_prefix", run(plain_prefix, 0, false).await),
            ("error_chunk", run(error_chunk, 0, false).await),
            ("error_event", run(error_event, 0, false).await),
            (
                "truncated_without_output",
                run(empty_truncated, 0, false).await,
            ),
            ("upstream_error", run(full, 250, true).await),
            ("empty", run(String::new(), 0, false).await),
        ],
    );
}

// ---------------------------------------------------------------------------
// Anthropic SSE → Responses SSE (streaming_codex_anthropic.rs)
// ---------------------------------------------------------------------------

fn anthropic_full_stream() -> String {
    named_frames(&[
        json!({"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-test","content":[],"usage":{"input_tokens":20,"output_tokens":1,"cache_read_input_tokens":6,"cache_creation_input_tokens":null}}}),
        json!({"type":"ping"}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Consider"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":" it."}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig-abc"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"redacted_thinking","data":"opaque"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"content_block_start","index":2,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Running "}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"tools ✓"}}),
        json!({"type":"content_block_stop","index":2}),
        json!({"type":"content_block_start","index":3,"content_block":{"type":"tool_use","id":"toolu_1","name":"shell","input":{}}}),
        json!({"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":"{\"cmd\":"}}),
        json!({"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":" \"ls\"}"}}),
        json!({"type":"content_block_stop","index":3}),
        json!({"type":"content_block_start","index":4,"content_block":{"type":"tool_use","id":"toolu_2","name":"Read","input":{}}}),
        json!({"type":"content_block_delta","index":4,"delta":{"type":"input_json_delta","partial_json":"{\"file_path\":\"/x\",\"pages\":\"\"}"}}),
        json!({"type":"content_block_stop","index":4}),
        json!({"type":"content_block_start","index":5,"content_block":{"type":"tool_use","id":"toolu_3","name":"apply_patch","input":{}}}),
        json!({"type":"content_block_delta","index":5,"delta":{"type":"input_json_delta","partial_json":"{\"input\":\"*** Begin\"}"}}),
        json!({"type":"content_block_stop","index":5}),
        json!({"type":"content_block_start","index":6,"content_block":{"type":"tool_use","id":"toolu_4","name":"mcp__lookup","input":{"q":"from start"}}}),
        json!({"type":"content_block_stop","index":6}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":42,"cache_creation_input_tokens":3}}),
        json!({"type":"message_stop"}),
    ])
}

#[tokio::test]
async fn golden_stream_anthropic_to_responses() {
    let run = |body: String, size: usize, fail: bool| async move {
        collect(create_responses_sse_stream_from_anthropic_with_context(
            futures::stream::iter(chunks(&body, size, fail)),
            codex_tool_context(),
        ))
        .await
    };

    let max_tokens = named_frames(&[
        json!({"type":"message_start","message":{"id":"resp_keep","model":"m","usage":{"input_tokens":3}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"pre"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"fix"}}),
        json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":5}}),
    ]);
    let refusal = named_frames(&[
        json!({"type":"message_start","message":{"id":"m2","model":"m"}}),
        json!({"type":"message_delta","delta":{"stop_reason":"refusal"}}),
        json!({"type":"message_stop"}),
    ]);
    let truncated_output = named_frames(&[
        json!({"type":"message_start","message":{"id":"m3","model":"m"}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_t","name":"shell","input":{}}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"cmd\":\"l"}}),
    ]);
    let truncated_empty =
        named_frames(&[json!({"type":"message_start","message":{"id":"m4","model":"m"}})]);
    let error_event = named_frames(&[
        json!({"type":"message_start","message":{"id":"m5","model":"m"}}),
        json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}),
        json!({"type":"message_stop"}),
    ]);
    let no_trailing = named_frames(&[
        json!({"type":"message_start","message":{"id":"m6","model":"m"}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"tail"}}),
        json!({"type":"content_block_stop","index":0}),
    ]) + "event: message_stop\ndata: {\"type\":\"message_stop\"}";
    let json_body = serde_json::to_string_pretty(&json!({
        "id":"msg_j","type":"message","role":"assistant","model":"m",
        "content":[
            {"type":"thinking","thinking":"hmm","signature":"s1"},
            {"type":"text","text":"Done."},
            {"type":"tool_use","id":"toolu_j","name":"shell","input":{"cmd":"pwd"}}
        ],
        "stop_reason":"tool_use","usage":{"input_tokens":4,"output_tokens":2}
    }))
    .unwrap()
    .replace('\n', "\n\n");
    let json_error =
        json!({"type":"error","error":{"type":"invalid_request_error","message":"bad"}})
            .to_string();

    snapshot(
        "stream_anthropic_to_responses",
        vec![
            (
                "full_chunked",
                run(anthropic_full_stream(), 27, false).await,
            ),
            ("full_whole", run(anthropic_full_stream(), 0, false).await),
            ("max_tokens_no_stop", run(max_tokens, 0, false).await),
            ("refusal", run(refusal, 0, false).await),
            (
                "truncated_with_output",
                run(truncated_output, 0, false).await,
            ),
            ("truncated_empty", run(truncated_empty, 0, false).await),
            ("error_event", run(error_event, 0, false).await),
            ("no_trailing_blank_line", run(no_trailing, 9, false).await),
            ("json_body", run(json_body, 33, false).await),
            ("json_error_body", run(json_error, 0, false).await),
            (
                "upstream_error",
                run(anthropic_full_stream(), 400, true).await,
            ),
            ("empty", run(String::new(), 0, false).await),
        ],
    );
}

// ---------------------------------------------------------------------------
// Non-stream Anthropic SSE aggregation (transform_codex_anthropic.rs)
// ---------------------------------------------------------------------------

#[test]
fn golden_anthropic_sse_aggregation() {
    let aggregate = |body: &str| match anthropic_sse_to_message_value(body) {
        Ok(v) => v,
        Err(e) => json!({"error": e.to_string()}),
    };
    let truncated = named_frames(&[
        json!({"type":"message_start","message":{"id":"m","model":"m","usage":{"input_tokens":1,"output_tokens":0}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"half"}}),
    ]);
    let tail = anthropic_full_stream().trim_end().to_string();
    let mut map = Map::new();
    map.insert("full".into(), aggregate(&anthropic_full_stream()));
    map.insert("no_trailing_blank_line".into(), aggregate(&tail));
    map.insert("truncated".into(), aggregate(&truncated));
    map.insert(
        "only_start".into(),
        aggregate(&named_frames(&[
            json!({"type":"message_start","message":{"id":"m"}}),
        ])),
    );
    map.insert(
        "error_event".into(),
        aggregate(&named_frames(&[
            json!({"type":"error","error":{"message":"bad"}}),
        ])),
    );
    map.insert("no_message_start".into(), aggregate("data: [DONE]\n\n"));
    assert_golden("aggregate_anthropic_sse", &Value::Object(map));
}

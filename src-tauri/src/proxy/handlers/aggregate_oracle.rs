//! REF-20: the SSE → JSON aggregators as they were before they were rebuilt
//! on the streaming decoders + `StreamFold` (test-only oracle), and the
//! differential test that pins the rebuilt aggregators to them over every
//! streaming corpus input.

use crate::proxy::error::ProxyError;
use crate::proxy::sse::{Codec, SseFrame};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// 把 OpenAI Responses SSE 流聚合成一个完整的 Responses JSON 对象，供下游转成 Anthropic
/// 非流响应。仅在 Codex OAuth 把 `stream:false` 强制升级为 SSE 的场景下调用。
///
/// 基于 `proxy::sse` 的 `Codec`/`SseFrame`（REF-20）：`Codec` 同时支持
/// `\n\n` 与 `\r\n\r\n` 两种分隔符，`SseFrame` 兼容带/不带空格的字段写法。
pub(super) fn responses_sse_to_response_value(body: &str) -> Result<Value, ProxyError> {
    let mut codec = crate::proxy::sse::Codec::from_text(body.trim_start_matches('\u{feff}'));
    let mut completed_response: Option<Value> = None;
    let mut output_items = Vec::new();

    // strict=false 用于残余尾块：截断的半截 JSON 忽略而非报错，避免破坏
    // 已聚合好的完整响应（codex_oauth 聚合路径也复用本函数）
    let mut process_block = |block: &str, strict: bool| -> Result<(), ProxyError> {
        // 残余尾块（strict=false）在已拿到 completed 后整体跳过——codex_oauth 聚合
        // 路径也复用本函数，已完成后再执行残余里的完整 response.failed/杂事件会把
        // 成功响应翻成 422（C8）。
        if !strict && completed_response.is_some() {
            return Ok(());
        }
        // REF-20: frames are parsed by the shared SSE codec types.
        let frame = SseFrame::parse_lenient(block);
        let event_name = frame.event.as_deref().unwrap_or("");
        let Some(data_str) = frame.data() else {
            return Ok(());
        };
        if data_str.trim() == "[DONE]" {
            return Ok(());
        }

        let data: Value = match serde_json::from_str(&data_str) {
            Ok(v) => v,
            Err(_) if !strict => return Ok(()),
            Err(e) => {
                return Err(ProxyError::TransformError(format!(
                    "Failed to parse upstream SSE event: {e}"
                )))
            }
        };

        match event_name {
            "response.output_item.done" => {
                if let Some(item) = data.get("item") {
                    output_items.push(item.clone());
                }
            }
            "response.completed" => {
                completed_response = Some(data.get("response").cloned().unwrap_or(data));
            }
            "response.failed" => {
                let message = data
                    .pointer("/response/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("response.failed event received");
                return Err(ProxyError::TransformError(message.to_string()));
            }
            _ => {}
        }
        Ok(())
    };

    while let Some(block) = codec.next_block() {
        process_block(&block, true)?;
    }
    // 最后一个事件后可能没有空行分隔（错标 SSE 兜底/非规范上游常见）：
    // 残余 buffer 当最后一块处理，否则尾部的 response.completed 会被丢掉。
    // 已完成时的跳过判定在闭包内（C8）。
    process_block(codec.pending(), false)?;

    let mut response = completed_response.ok_or_else(|| {
        ProxyError::TransformError("No response.completed event in upstream SSE".to_string())
    })?;

    if !output_items.is_empty() {
        if let Some(obj) = response.as_object_mut() {
            obj.insert("output".to_string(), Value::Array(output_items));
        } else {
            return Err(ProxyError::TransformError(
                "response.completed payload is not an object".to_string(),
            ));
        }
    }

    Ok(response)
}

/// Aggregates an Anthropic Messages **SSE stream** (with no Content-Type marker)
/// back into a single Anthropic non-streaming message JSON.
///
/// Used as a fallback: the upstream returned an SSE body for a `stream:false`
/// request but without the `text/event-stream` header (symmetric to the
/// `body_looks_like_sse` fallback on the chat / claude side, see #2234). The
/// aggregated message can be handed directly to [`anthropic_response_to_responses`].
///
/// It also tolerates the last event missing a trailing blank line (truncated
/// stream): after looping over complete event blocks, it processes the residual
/// buffer as the last event.
pub(super) fn anthropic_sse_to_message_value(body: &str) -> Result<Value, ProxyError> {
    let mut message: Option<Value> = None;
    // Collect blocks by content index along with the partial_json accumulator for their tool_use.
    let mut blocks: BTreeMap<u64, Value> = BTreeMap::new();
    let mut json_accum: BTreeMap<u64, String> = BTreeMap::new();
    let mut stop_reason: Option<String> = None;
    let mut delta_output_tokens: Option<u64> = None;
    let mut saw_message_stop = false;

    let mut codec = Codec::from_text(body);
    let process_block = |block: &str,
                         message: &mut Option<Value>,
                         blocks: &mut BTreeMap<u64, Value>,
                         json_accum: &mut BTreeMap<u64, String>,
                         stop_reason: &mut Option<String>,
                         delta_output_tokens: &mut Option<u64>,
                         saw_message_stop: &mut bool|
     -> Result<(), ProxyError> {
        // REF-20: frames come from the shared SSE codec types.
        let data = SseFrame::parse(block).data().unwrap_or_default();
        if data.trim().is_empty() || data.trim() == "[DONE]" {
            return Ok(());
        }
        let value: Value = match serde_json::from_str(data.trim()) {
            Ok(v) => v,
            Err(_) => return Ok(()), // Skip events that cannot be parsed (ping, etc.)
        };
        match value.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "message_start" => {
                if let Some(msg) = value.get("message") {
                    *message = Some(msg.clone());
                }
            }
            "content_block_start" => {
                if let Some(index) = value.get("index").and_then(|v| v.as_u64()) {
                    let block = value.get("content_block").cloned().unwrap_or(json!({}));
                    blocks.insert(index, block);
                    json_accum.entry(index).or_default();
                }
            }
            "content_block_delta" => {
                if let Some(index) = value.get("index").and_then(|v| v.as_u64()) {
                    let delta = value.get("delta").cloned().unwrap_or(json!({}));
                    match delta.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                        "text_delta" => {
                            if let Some(text) = delta.get("text").and_then(|t| t.as_str()) {
                                append_str_field(
                                    blocks.entry(index).or_insert(json!({})),
                                    "text",
                                    text,
                                );
                            }
                        }
                        "thinking_delta" => {
                            if let Some(text) = delta.get("thinking").and_then(|t| t.as_str()) {
                                append_str_field(
                                    blocks.entry(index).or_insert(json!({})),
                                    "thinking",
                                    text,
                                );
                            }
                        }
                        "signature_delta" => {
                            if let Some(sig) = delta.get("signature").and_then(|t| t.as_str()) {
                                blocks.entry(index).or_insert(json!({}))["signature"] = json!(sig);
                            }
                        }
                        "input_json_delta" => {
                            if let Some(partial) =
                                delta.get("partial_json").and_then(|t| t.as_str())
                            {
                                json_accum.entry(index).or_default().push_str(partial);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                if let Some(index) = value.get("index").and_then(|v| v.as_u64()) {
                    if let Some(accum) = json_accum.get(&index) {
                        if !accum.trim().is_empty() {
                            let parsed: Value =
                                serde_json::from_str(accum).unwrap_or_else(|_| json!({}));
                            if let Some(block) = blocks.get_mut(&index) {
                                block["input"] = parsed;
                            }
                        }
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = value.pointer("/delta/stop_reason").and_then(|v| v.as_str()) {
                    *stop_reason = Some(reason.to_string());
                }
                if let Some(output) = value
                    .pointer("/usage/output_tokens")
                    .and_then(|v| v.as_u64())
                {
                    *delta_output_tokens = Some(output);
                }
            }
            "message_stop" => *saw_message_stop = true,
            "error" => {
                let msg = value
                    .pointer("/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("upstream anthropic SSE error");
                return Err(ProxyError::TransformError(format!(
                    "anthropic SSE error event: {msg}"
                )));
            }
            _ => {}
        }
        Ok(())
    };

    while let Some(block) = codec.next_block() {
        process_block(
            &block,
            &mut message,
            &mut blocks,
            &mut json_accum,
            &mut stop_reason,
            &mut delta_output_tokens,
            &mut saw_message_stop,
        )?;
    }
    // Tolerate the last event missing a trailing blank line (truncated stream).
    let rest = codec.pending().to_string();
    if !rest.trim().is_empty() {
        process_block(
            &rest,
            &mut message,
            &mut blocks,
            &mut json_accum,
            &mut stop_reason,
            &mut delta_output_tokens,
            &mut saw_message_stop,
        )?;
    }

    let mut message = message.ok_or_else(|| {
        ProxyError::TransformError(
            "anthropic SSE aggregation: missing message_start event".to_string(),
        )
    })?;

    if !saw_message_stop && stop_reason.is_none() {
        if blocks.is_empty() {
            return Err(ProxyError::TransformError(
                "anthropic SSE aggregation: stream ended before message_stop".to_string(),
            ));
        }
        // Preserve partial content but make the truncation visible to Codex instead
        // of returning a normal completed response.
        stop_reason = Some("max_tokens".to_string());
    }

    // Merge in the content blocks (ordered by index), stop_reason, and the cumulative output_tokens.
    let content: Vec<Value> = blocks.into_values().collect();
    message["content"] = json!(content);
    if let Some(reason) = stop_reason {
        message["stop_reason"] = json!(reason);
    }
    if let Some(output) = delta_output_tokens {
        // message_delta's usage.output_tokens is a cumulative value, overriding the 0 from message_start.
        if let Some(usage) = message.get_mut("usage").and_then(|u| u.as_object_mut()) {
            usage.insert("output_tokens".to_string(), json!(output));
        }
    }

    Ok(message)
}

/// Appends content to a string field of a JSON object (creating it if absent).
fn append_str_field(block: &mut Value, field: &str, text: &str) {
    let existing = block
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    block[field] = json!(format!("{existing}{text}"));
}

/// Every streaming corpus input of `kind`: `(id, sse)`.
fn corpus_inputs(kind: &str) -> Vec<(String, String)> {
    let mut inputs = Vec::new();
    for file in ["generated_corpus.jsonl", "recorded_corpus.jsonl"] {
        let path = format!(
            "{}/tests/fixtures/bridge/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        for line in std::fs::read_to_string(path).expect("corpus").lines() {
            if line.trim().is_empty() {
                continue;
            }
            let case: Value = serde_json::from_str(line).expect("corpus line");
            if case["kind"] == kind {
                let sse = case["input"]
                    .as_str()
                    .or(case["input"]["sse"].as_str())
                    .unwrap_or_default()
                    .to_string();
                inputs.push((case["id"].as_str().unwrap_or_default().to_string(), sse));
            }
        }
    }
    inputs
}

/// Compare rebuilt and legacy outputs. Both failing counts as equal (the
/// wording may differ). Cases matching an `improved` entry are where the
/// rebuilt aggregator follows the streaming decoder and succeeds; there it
/// only has to succeed.
fn differential(
    kind: &str,
    improved: &[(&str, &str)],
    run: impl Fn(&str) -> (Result<Value, String>, Result<Value, String>),
) {
    let inputs = corpus_inputs(kind);
    assert!(inputs.len() >= 30, "{kind}: only {} inputs", inputs.len());
    let mut diffs = Vec::new();
    for (id, sse) in &inputs {
        let (new, old) = run(sse);
        if improved.iter().any(|(pattern, _)| id.contains(pattern)) {
            if new.is_err() {
                diffs.push(format!("{id}: rebuilt aggregator failed: {new:?}"));
            }
            continue;
        }
        if new.is_err() && old.is_err() {
            continue;
        }
        if new != old {
            diffs.push(format!("{id}\n  legacy:  {old:?}\n  rebuilt: {new:?}"));
        }
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
}

#[test]
fn responses_aggregator_matches_legacy_over_the_corpus() {
    use crate::proxy::providers::bridge::anthropic::encode_response;
    use crate::proxy::providers::transform_responses::responses_to_anthropic;
    differential(
        "r2a_stream",
        &[
            (
                "-incomplete:",
                "response.incomplete is a terminal event (the legacy aggregator only \
                 accepted response.completed and failed these turns)",
            ),
            (
                "rec-151-",
                "vendor-doc sample with the text deltas elided; the decoder follows the \
                 deltas like the streaming path does",
            ),
        ],
        |sse| {
            let new = super::aggregate::responses_sse_to_ir(sse)
                .map(|response| encode_response(&response))
                .map_err(|e| e.to_string());
            let old = responses_sse_to_response_value(sse)
                .and_then(responses_to_anthropic)
                .map_err(|e| e.to_string());
            (new, old)
        },
    );
}

#[test]
fn anthropic_aggregator_matches_legacy_over_the_corpus() {
    use crate::proxy::providers::bridge::openai_responses::encode_response;
    use crate::proxy::providers::transform_codex_anthropic::anthropic_response_to_responses_with_context;
    use crate::proxy::providers::transform_codex_chat::CodexToolContext;
    let ctx = CodexToolContext::default();
    // Usage is compared apart (see the test below): the rebuilt aggregator
    // merges every usage object (message_start + message_delta, as the stream
    // does), the legacy one took only `output_tokens` from message_delta.
    let without_usage = |value: Value| {
        let mut value = value;
        if let Some(object) = value.as_object_mut() {
            object.remove("usage");
        }
        value
    };
    differential(
        "a2r_stream",
        &[
            (
                "unclosed-",
                "a tool_use block that is never closed keeps its streamed input (the \
                 legacy aggregator set the input only on content_block_stop)",
            ),
            (
                "event-name-only",
                "events typed only by their `event:` line are decoded, as in the stream",
            ),
            (
                "rec-035-",
                "vendor-doc sample with elided JSON; message_stop alone ends the turn",
            ),
        ],
        |sse| {
            let new = super::aggregate::anthropic_sse_to_ir(sse)
                .map(|response| without_usage(encode_response(&response, &ctx)))
                .map_err(|e| e.to_string());
            let old = anthropic_sse_to_message_value(sse)
                .and_then(|message| anthropic_response_to_responses_with_context(message, &ctx))
                .map(without_usage)
                .map_err(|e| e.to_string());
            (new, old)
        },
    );
}

#[test]
fn anthropic_aggregator_merges_message_delta_usage() {
    let sse = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"model\":\"c\",",
        "\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,",
        "\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,",
        "\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},",
        "\"usage\":{\"output_tokens\":7,\"cache_read_input_tokens\":3}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );
    let response = super::aggregate::anthropic_sse_to_ir(sse).unwrap();
    let usage =
        crate::proxy::providers::bridge::anthropic::encode_response(&response)["usage"].clone();
    assert_eq!(usage["input_tokens"], 10);
    assert_eq!(usage["output_tokens"], 7);
    assert_eq!(usage["cache_read_input_tokens"], 3);
}

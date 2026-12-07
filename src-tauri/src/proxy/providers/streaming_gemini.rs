//! Gemini Native streaming conversion module.
//!
//! Converts Gemini `streamGenerateContent?alt=sse` chunks into Anthropic-style
//! SSE events for Claude-compatible clients.

use super::gemini_shadow::{GeminiShadowStore, GeminiToolCallMeta};
use super::transform_gemini::{
    build_anthropic_usage, gemini_stop_reason, is_synthesized_tool_call_id,
    rectify_tool_call_parts, synthesize_tool_call_id, AnthropicToolSchemaHints, GeminiStop,
};
use crate::proxy::sse::{append_utf8_safe, strip_sse_field, take_sse_block};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// Maps an in-band Gemini `{"error": {...}}` payload onto an Anthropic error
/// type and message.
fn gemini_inband_error(error: &Value) -> (&'static str, String) {
    let status = error.get("status").and_then(Value::as_str).unwrap_or("");
    let code = error.get("code").and_then(Value::as_u64);
    let error_type = match (status, code) {
        ("RESOURCE_EXHAUSTED", _) | (_, Some(429)) => "rate_limit_error",
        ("UNAVAILABLE", _) | (_, Some(503)) => "overloaded_error",
        _ => "api_error",
    };
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .filter(|message| !message.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("Gemini upstream error: {error}"));
    (error_type, message)
}

fn extract_visible_text(parts: &[Value]) -> String {
    parts
        .iter()
        .filter(|part| part.get("thought").and_then(|value| value.as_bool()) != Some(true))
        .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
        .collect::<String>()
}

/// Collects the `functionCall` parts of one chunk. `parts` must already have
/// been passed through `rectify_tool_call_parts`.
fn extract_tool_calls(parts: &[Value]) -> Vec<GeminiToolCallMeta> {
    parts
        .iter()
        .filter_map(|part| {
            let function_call = part.get("functionCall")?;
            // Treat an explicit empty-string id as equivalent to a missing
            // one. Some Gemini relays serialize absent ids as `"id": ""`;
            // without this filter the `Some("")` value would flow into
            // `merge_tool_call_snapshots`, match itself across chunks, and
            // collapse parallel no-id calls into a single snapshot with an
            // empty-string tool_use id.
            let id = function_call
                .get("id")
                .and_then(|value| value.as_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            Some(GeminiToolCallMeta::new(
                id,
                function_call
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or(""),
                function_call
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
                part.get("thoughtSignature")
                    .or_else(|| part.get("thought_signature"))
                    .and_then(|value| value.as_str()),
            ))
        })
        .collect()
}

fn extract_text_thought_signature(parts: &[Value]) -> Option<String> {
    parts
        .iter()
        .filter(|part| part.get("text").is_some() && part.get("functionCall").is_none())
        .filter_map(|part| {
            part.get("thoughtSignature")
                .or_else(|| part.get("thought_signature"))
                .and_then(|value| value.as_str())
        })
        .next_back()
        .map(ToString::to_string)
}

/// Whether `incoming` arguments can be a later snapshot of the call whose
/// arguments were `previous`: nothing recorded yet, every recorded key kept
/// with an equal value (new keys may appear), or an identical value.
fn tool_call_args_extend(previous: &Value, incoming: &Value) -> bool {
    match (previous, incoming) {
        (Value::Null, _) => true,
        (Value::Object(previous), _) if previous.is_empty() => true,
        (Value::Object(previous), Value::Object(incoming)) => previous
            .iter()
            .all(|(key, value)| incoming.get(key) == Some(value)),
        _ => previous == incoming,
    }
}

/// The snapshot at `position` when `incoming` can be a later snapshot of the
/// same call: it existed before this chunk, has no genuine Gemini id, calls
/// the same function and its arguments are extended by `incoming`'s.
fn positional_snapshot_match(
    tool_call_snapshots: &[GeminiToolCallMeta],
    snapshots_before_chunk: usize,
    position: usize,
    incoming: &GeminiToolCallMeta,
) -> Option<usize> {
    if position >= snapshots_before_chunk {
        return None;
    }
    let existing = tool_call_snapshots.get(position)?;
    let id_is_ours = existing
        .id
        .as_deref()
        .is_none_or(is_synthesized_tool_call_id);
    (id_is_ours
        && existing.name == incoming.name
        && tool_call_args_extend(&existing.args, &incoming.args))
    .then_some(position)
}

/// Folds the function calls of one chunk into the snapshots of the whole
/// stream.
///
/// Gemini (and the relays in front of it) may send each chunk either as the
/// cumulative snapshot of `content.parts` or as an increment holding only the
/// new parts. An incoming call is therefore mapped back onto an existing
/// snapshot as follows:
///
/// 1. If both sides carry a genuine Gemini id, match by id.
/// 2. Otherwise match by position in the chunk's `parts` array, but only when
///    the snapshot at that position has no genuine id, calls the same
///    function and the incoming arguments extend its arguments (see
///    `tool_call_args_extend`). This keeps a cumulative snapshot (including
///    one that upgrades a synthesized id to a genuine one) on its call, while
///    a different call arriving at the same position in a later incremental
///    chunk becomes a new call instead of overwriting the earlier one.
/// 3. Anything else is a new call with a freshly synthesized id. A positional
///    match never targets a snapshot pushed by an earlier part of the same
///    chunk, so two id-less parts of one chunk stay two calls.
///
/// Two identical id-less calls (same name and arguments) sent in separate
/// incremental chunks still collapse into one: they are indistinguishable from
/// a repeated cumulative snapshot without ids. Matching by `name` alone is
/// deliberately not done: it merged parallel calls to the same function.
fn merge_tool_call_snapshots(
    tool_call_snapshots: &mut Vec<GeminiToolCallMeta>,
    incoming: Vec<GeminiToolCallMeta>,
) {
    let snapshots_before_chunk = tool_call_snapshots.len();
    for (position, mut tool_call) in incoming.into_iter().enumerate() {
        // Treat an empty-string id as "missing" throughout this function.
        // `extract_tool_calls` already filters `""` at the source, but upstream
        // callers that build `GeminiToolCallMeta` by hand (tests, future code)
        // could still send `Some("")` — collapsing it here keeps the invariant
        // local to this merge step.
        if tool_call.id.as_deref() == Some("") {
            tool_call.id = None;
        }

        let existing_index = tool_call
            .id
            .as_deref()
            .and_then(|incoming_id| {
                tool_call_snapshots
                    .iter()
                    .position(|existing| existing.id.as_deref() == Some(incoming_id))
            })
            // With a genuine incoming id this is the "synthesized -> real id
            // upgrade" case: the first chunk of a call arrived without an id
            // (we synthesized one) and a later cumulative chunk carries the
            // genuine id. A pure id match would push a duplicate `tool_use`;
            // merging keeps the real id via `or(preserved_id)` below.
            .or_else(|| {
                positional_snapshot_match(
                    tool_call_snapshots,
                    snapshots_before_chunk,
                    position,
                    &tool_call,
                )
            });

        if let Some(index) = existing_index {
            // Preserve any synthesized id assigned on a previous chunk so the
            // Anthropic-visible id stays stable across the whole stream.
            // When incoming carries a real Gemini id and the slot holds a
            // synthesized one, `Some(real).or(Some(synth)) == Some(real)`
            // so the upgrade wins naturally.
            let preserved_id = tool_call_snapshots[index].id.clone();
            tool_call.id = tool_call.id.or(preserved_id);

            // Preserve `thought_signature` across chunks. Gemini's cumulative
            // stream may include `thoughtSignature` on one chunk and omit it
            // on a subsequent cumulative snapshot of the same part, even
            // though the signature still belongs to the call. A blind
            // overwrite would drop it, so the shadow turn we record (and
            // later replay) would be missing `thoughtSignature` and the
            // upstream would reject the follow-up for invalid signature.
            if tool_call.thought_signature.is_none() {
                tool_call
                    .thought_signature
                    .clone_from(&tool_call_snapshots[index].thought_signature);
            }
        }
        if tool_call.id.is_none() {
            tool_call.id = Some(synthesize_tool_call_id());
        }

        match existing_index {
            Some(index) => tool_call_snapshots[index] = tool_call,
            None => tool_call_snapshots.push(tool_call),
        }
    }
}

fn build_shadow_assistant_parts(
    text: Option<&str>,
    text_thought_signature: Option<&str>,
    tool_calls: &[GeminiToolCallMeta],
) -> Vec<Value> {
    let mut parts = Vec::new();

    if text.filter(|text| !text.is_empty()).is_some() || text_thought_signature.is_some() {
        let mut part = json!({
            "text": text.unwrap_or("")
        });
        if let Some(signature) = text_thought_signature {
            part["thoughtSignature"] = json!(signature);
        }
        parts.push(part);
    }

    for tool_call in tool_calls {
        let mut part = json!({
            "functionCall": {
                "id": tool_call.id.clone().unwrap_or_default(),
                "name": tool_call.name,
                "args": tool_call.args
            }
        });

        if let Some(signature) = &tool_call.thought_signature {
            part["thoughtSignature"] = json!(signature);
        }

        parts.push(part);
    }

    parts
}

fn encode_sse(event_name: &str, payload: &Value) -> Bytes {
    Bytes::from(format!(
        "event: {event_name}\ndata: {}\n\n",
        serde_json::to_string(payload).unwrap_or_default()
    ))
}

fn encode_error(error_type: &str, message: &str) -> Bytes {
    encode_sse(
        "error",
        &json!({
            "type": "error",
            "error": {
                "type": error_type,
                "message": message
            }
        }),
    )
}

pub fn create_anthropic_sse_stream_from_gemini<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    shadow_store: Option<Arc<GeminiShadowStore>>,
    provider_id: Option<String>,
    session_id: Option<String>,
    tool_schema_hints: Option<AnthropicToolSchemaHints>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut buffer = String::new();
        let mut utf8_remainder = Vec::new();
        let mut message_id: Option<String> = None;
        let mut current_model: Option<String> = None;
        let mut has_sent_message_start = false;
        let mut accumulated_text = String::new();
        let mut text_block_index: Option<u32> = None;
        let mut next_content_index: u32 = 0;
        let mut open_indices: HashSet<u32> = HashSet::new();
        let mut tool_call_snapshots: Vec<GeminiToolCallMeta> = Vec::new();
        let mut text_thought_signature: Option<String> = None;
        let mut latest_usage: Option<Value> = None;
        let mut latest_finish_reason: Option<String> = None;
        let mut blocked_text: Option<String> = None;
        let mut upstream_done = false;

        // Append an EOF sentinel so a final SSE event without its trailing
        // blank line (common behind buffering reverse proxies) is still
        // parsed; dropping it would lose the finishReason and turn a complete
        // stream into a reported truncation.
        let stream = stream
            .map(|result| (result, false))
            .chain(futures::stream::once(async {
                (Ok::<Bytes, E>(Bytes::new()), true)
            }));
        tokio::pin!(stream);

        while let Some((chunk, is_eof)) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);
                    if is_eof && !buffer.trim().is_empty() {
                        buffer.push_str("\n\n");
                    }

                    while let Some(block) = take_sse_block(&mut buffer) {
                        if block.trim().is_empty() {
                            continue;
                        }

                        let mut data_lines: Vec<String> = Vec::new();
                        for line in block.lines() {
                            if let Some(data) = strip_sse_field(line, "data") {
                                data_lines.push(data.to_string());
                            }
                        }

                        if data_lines.is_empty() {
                            continue;
                        }

                        let data = data_lines.join("\n");
                        if data.trim() == "[DONE]" {
                            upstream_done = true;
                            break;
                        }

                        let chunk_json: Value = match serde_json::from_str(&data) {
                            Ok(value) => value,
                            Err(_) => continue,
                        };

                        // An in-band error ends the turn; it must not be
                        // finalized as a successful (empty) message.
                        if let Some(error) = chunk_json.get("error").filter(|error| !error.is_null()) {
                            let (error_type, message) = gemini_inband_error(error);
                            log::warn!("[Claude/Gemini] Upstream stream error ({error_type}): {message}");
                            yield Ok(encode_error(error_type, &message));
                            return;
                        }

                        if message_id.is_none() {
                            message_id = chunk_json
                                .get("responseId")
                                .and_then(|value| value.as_str())
                                .map(ToString::to_string);
                        }
                        if current_model.is_none() {
                            current_model = chunk_json
                                .get("modelVersion")
                                .and_then(|value| value.as_str())
                                .map(ToString::to_string);
                        }
                        if let Some(usage) = chunk_json.get("usageMetadata") {
                            latest_usage = Some(usage.clone());
                        }

                        if !has_sent_message_start {
                            let event = json!({
                                "type": "message_start",
                                "message": {
                                    "id": message_id.clone().unwrap_or_default(),
                                    "type": "message",
                                    "role": "assistant",
                                    "model": current_model.clone().unwrap_or_default(),
                                    "usage": build_anthropic_usage(chunk_json.get("usageMetadata"))
                                }
                            });
                            yield Ok(encode_sse("message_start", &event));
                            has_sent_message_start = true;
                        }

                        if let Some(reason) = chunk_json
                            .get("promptFeedback")
                            .and_then(|value| value.get("blockReason"))
                            .and_then(|value| value.as_str())
                        {
                            blocked_text = Some(format!("Request blocked by Gemini safety filters: {reason}"));
                        }

                        if let Some(candidate) = chunk_json
                            .get("candidates")
                            .and_then(|value| value.as_array())
                            .and_then(|value| value.first())
                        {
                            if let Some(reason) = candidate.get("finishReason").and_then(|value| value.as_str()) {
                                latest_finish_reason = Some(reason.to_string());
                            }
                            if let Some(parts) = candidate
                                .get("content")
                                .and_then(|value| value.get("parts"))
                                .and_then(|value| value.as_array())
                            {
                                if let Some(signature) = extract_text_thought_signature(parts) {
                                    text_thought_signature = Some(signature);
                                }
                                if parts.iter().any(|part| part.get("functionCall").is_some()) {
                                    let mut rectified_parts = parts.clone();
                                    rectify_tool_call_parts(&mut rectified_parts, tool_schema_hints.as_ref());
                                    merge_tool_call_snapshots(
                                        &mut tool_call_snapshots,
                                        extract_tool_calls(&rectified_parts),
                                    );
                                }
                                let visible_text = extract_visible_text(parts);
                                if !visible_text.is_empty() {
                                    let is_cumulative = visible_text.starts_with(&accumulated_text);
                                    let delta = if is_cumulative {
                                        visible_text[accumulated_text.len()..].to_string()
                                    } else {
                                        visible_text.clone()
                                    };

                                    if !delta.is_empty() {
                                        let index = *text_block_index.get_or_insert_with(|| {
                                            let assigned = next_content_index;
                                            next_content_index += 1;
                                            assigned
                                        });

                                        if !open_indices.contains(&index) {
                                            let start_event = json!({
                                                "type": "content_block_start",
                                                "index": index,
                                                "content_block": {
                                                    "type": "text",
                                                    "text": ""
                                                }
                                            });
                                            yield Ok(encode_sse("content_block_start", &start_event));
                                            open_indices.insert(index);
                                        }

                                        let delta_event = json!({
                                            "type": "content_block_delta",
                                            "index": index,
                                            "delta": {
                                                "type": "text_delta",
                                                "text": delta
                                            }
                                        });
                                        yield Ok(encode_sse("content_block_delta", &delta_event));
                                        if is_cumulative {
                                            accumulated_text = visible_text;
                                        } else {
                                            accumulated_text.push_str(&delta);
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if upstream_done {
                        break;
                    }
                }
                Err(error) => {
                    log::error!("[Claude/Gemini] Stream error: {error}");
                    yield Ok(encode_error("stream_error", &format!("Stream error: {error}")));
                    return;
                }
            }
        }

        let has_tool_calls = !tool_call_snapshots.is_empty();
        let has_visible_text = !accumulated_text.is_empty();
        let blocked = blocked_text.is_some();
        let outcome = if latest_finish_reason.is_none() && !blocked {
            // Gemini always sends a finishReason on the final candidate chunk,
            // so EOF without one means the stream was cut short. Only partial
            // text can be finalized (as max_tokens); tool-call arguments may
            // be incomplete and an empty turn carries nothing usable.
            if has_visible_text && !has_tool_calls {
                log::warn!("[Claude/Gemini] Stream ended without finishReason; reporting partial text as max_tokens");
                Ok("max_tokens")
            } else {
                let detail = if has_tool_calls {
                    "tool call arguments may be incomplete"
                } else {
                    "no output was produced"
                };
                Err((
                    "stream_truncated",
                    format!("Gemini stream ended before a finishReason; {detail}"),
                ))
            }
        } else {
            match gemini_stop_reason(
                latest_finish_reason.as_deref(),
                has_tool_calls,
                has_visible_text || has_tool_calls,
                blocked,
            ) {
                GeminiStop::Reason(reason) => Ok(reason),
                GeminiStop::Failure(message) => Err(("api_error", message)),
            }
        };
        let stop_reason = match outcome {
            Ok(reason) => reason,
            Err((error_type, message)) => {
                log::warn!("[Claude/Gemini] Stream failed ({error_type}): {message}");
                yield Ok(encode_error(error_type, &message));
                return;
            }
        };

        if !has_sent_message_start {
            let event = json!({
                "type": "message_start",
                "message": {
                    "id": message_id.clone().unwrap_or_default(),
                    "type": "message",
                    "role": "assistant",
                    "model": current_model.clone().unwrap_or_default(),
                    "usage": build_anthropic_usage(latest_usage.as_ref())
                }
            });
            yield Ok(encode_sse("message_start", &event));
        }

        if accumulated_text.is_empty() {
            if let Some(blocked_text) = blocked_text.clone() {
                let index = *text_block_index.get_or_insert_with(|| {
                    let assigned = next_content_index;
                    next_content_index += 1;
                    assigned
                });

                if !open_indices.contains(&index) {
                    let start_event = json!({
                        "type": "content_block_start",
                        "index": index,
                        "content_block": {
                            "type": "text",
                            "text": ""
                        }
                    });
                    yield Ok(encode_sse("content_block_start", &start_event));
                    open_indices.insert(index);
                }

                let delta_event = json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {
                        "type": "text_delta",
                        "text": blocked_text
                    }
                });
                yield Ok(encode_sse("content_block_delta", &delta_event));
            }
        }

        if let Some(index) = text_block_index {
            if open_indices.remove(&index) {
                let stop_event = json!({
                    "type": "content_block_stop",
                    "index": index
                });
                yield Ok(encode_sse("content_block_stop", &stop_event));
            }
        }

        if let (Some(store), Some(provider_id), Some(session_id)) = (
            shadow_store.as_ref(),
            provider_id.as_deref(),
            session_id.as_deref(),
        ) {
            let tool_calls = tool_call_snapshots.clone();
            let shadow_text = if accumulated_text.is_empty() {
                blocked_text.as_deref()
            } else {
                Some(accumulated_text.as_str())
            };
            let shadow_parts = build_shadow_assistant_parts(
                shadow_text,
                text_thought_signature.as_deref(),
                &tool_calls,
            );
            if !shadow_parts.is_empty() {
                store.record_assistant_turn(
                    provider_id,
                    session_id,
                    json!({ "parts": shadow_parts }),
                    tool_calls.clone(),
                );
            }
        }

        // ------------------------------------------------------------------
        // Known trade-off: tool-call ordering vs. interleaved text.
        //
        // We emit all `tool_use` blocks *after* the final text
        // `content_block_stop` above. If Gemini returns parts interleaved
        // like `[text_a, functionCall_1, text_b, functionCall_2]`, the
        // Anthropic-facing stream reorders them into `[text(a+b),
        // tool_use_1, tool_use_2]`, whereas `gemini_to_anthropic_with_shadow_and_hints`
        // (non-streaming) preserves the original part order.
        //
        // This is intentional given the current design:
        //   1. Gemini `streamGenerateContent?alt=sse` delivers each chunk as
        //      a *cumulative* snapshot of `content.parts`. Emitting a
        //      `tool_use` content block on first observation would require
        //      closing the still-accumulating text block, then re-opening a
        //      new text block when more text arrives — producing many
        //      fragmented content blocks per message.
        //   2. Anthropic clients we target (claude-code and similar) consume
        //      a message's tool calls by scanning for `tool_use` blocks and
        //      do not depend on strict text ↔ tool interleaving for
        //      correctness of tool execution or result routing.
        //
        // If a future client requires strict part-order fidelity in the
        // streaming path, the fix is to track each part's original index,
        // segment the accumulated text into multiple content blocks at
        // tool-call boundaries, and flush in original order.
        // ------------------------------------------------------------------
        let tool_calls = tool_call_snapshots;
        for tool_call in &tool_calls {
            let index = next_content_index;
            next_content_index += 1;

            let start_event = json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {
                    "type": "tool_use",
                    "id": tool_call.id.clone().unwrap_or_default(),
                    "name": tool_call.name
                }
            });
            yield Ok(encode_sse("content_block_start", &start_event));

            let delta_event = json!({
                "type": "content_block_delta",
                "index": index,
                "delta": {
                    "type": "input_json_delta",
                    "partial_json": serde_json::to_string(&tool_call.args).unwrap_or_else(|_| "{}".to_string())
                }
            });
            yield Ok(encode_sse("content_block_delta", &delta_event));

            let stop_event = json!({
                "type": "content_block_stop",
                "index": index
            });
            yield Ok(encode_sse("content_block_stop", &stop_event));
        }

        let usage = build_anthropic_usage(latest_usage.as_ref());
        let message_delta = json!({
            "type": "message_delta",
            "delta": {
                "stop_reason": stop_reason,
                "stop_sequence": Value::Null
            },
            "usage": usage
        });
        yield Ok(encode_sse("message_delta", &message_delta));

        let message_stop = json!({ "type": "message_stop" });
        yield Ok(encode_sse("message_stop", &message_stop));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::providers::gemini_shadow::GeminiShadowStore;
    use crate::proxy::providers::transform_gemini::anthropic_to_gemini_with_shadow;
    use std::sync::Arc;

    fn collect_stream_output(chunks: Vec<&str>) -> String {
        let owned_chunks: Vec<String> = chunks.into_iter().map(ToString::to_string).collect();
        let stream = futures::stream::iter(
            owned_chunks
                .into_iter()
                .map(|chunk| Ok::<Bytes, std::io::Error>(Bytes::from(chunk))),
        );
        let converted = create_anthropic_sse_stream_from_gemini(stream, None, None, None, None);
        futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<Vec<_>>()
                .join("")
        })
    }

    fn collect_stream_output_with_shadow(
        chunks: Vec<&str>,
        store: Arc<GeminiShadowStore>,
        provider_id: &str,
        session_id: &str,
    ) -> String {
        let owned_chunks: Vec<String> = chunks.into_iter().map(ToString::to_string).collect();
        let stream = futures::stream::iter(
            owned_chunks
                .into_iter()
                .map(|chunk| Ok::<Bytes, std::io::Error>(Bytes::from(chunk))),
        );
        let converted = create_anthropic_sse_stream_from_gemini(
            stream,
            Some(store),
            Some(provider_id.to_string()),
            Some(session_id.to_string()),
            None,
        );
        futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<Vec<_>>()
                .join("")
        })
    }

    fn event_payloads(output: &str, event_name: &str) -> Vec<Value> {
        let header = format!("event: {event_name}");
        output
            .split("\n\n")
            .filter(|block| block.lines().next() == Some(header.as_str()))
            .filter_map(|block| {
                block
                    .lines()
                    .find_map(|line| line.strip_prefix("data: "))
                    .and_then(|data| serde_json::from_str(data).ok())
            })
            .collect()
    }

    #[test]
    fn truncated_text_stream_reports_max_tokens() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"rt\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
        ]);

        assert!(output.contains("\"text\":\"Hel\""));
        assert!(output.contains("event: content_block_stop"));
        assert!(
            output.contains("\"stop_reason\":\"max_tokens\""),
            "{output}"
        );
        assert!(!output.contains("\"stop_reason\":\"end_turn\""));
        assert!(output.contains("event: message_stop"));
        assert!(!output.contains("event: error"));
    }

    #[test]
    fn final_event_without_trailing_blank_line_is_processed() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"rf\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hello\"}]}}]}\n\n",
            "data: {\"responseId\":\"rf\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hello world\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"candidatesTokenCount\":2,\"totalTokenCount\":6}}",
        ]);

        assert!(output.contains("\"text\":\" world\""), "{output}");
        assert!(!output.contains("event: error"), "{output}");
        let deltas = event_payloads(&output, "message_delta");
        assert_eq!(deltas.len(), 1, "{output}");
        assert_eq!(deltas[0]["delta"]["stop_reason"], "end_turn");
        assert_eq!(deltas[0]["usage"]["output_tokens"], 2);
        assert!(output.contains("event: message_stop"));
    }

    #[test]
    fn empty_truncated_stream_reports_error() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"re\",\"modelVersion\":\"gemini-2.5-pro\",\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":4}}\n\n",
        ]);

        let errors = event_payloads(&output, "error");
        assert_eq!(errors.len(), 1, "{output}");
        assert_eq!(errors[0]["error"]["type"], "stream_truncated");
        assert!(!output.contains("event: message_delta"));
        assert!(!output.contains("event: message_stop"));

        let empty = collect_stream_output(vec![]);
        assert_eq!(event_payloads(&empty, "error").len(), 1, "{empty}");
        assert!(!empty.contains("event: message_stop"));
    }

    #[test]
    fn truncated_tool_call_stream_reports_error_without_shadow() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"rtt\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Running\"},{\"functionCall\":{\"id\":\"call_1\",\"name\":\"Bash\",\"args\":{\"command\":\"ls\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
            ],
            store.clone(),
            "provider-t",
            "session-t",
        );

        let errors = event_payloads(&output, "error");
        assert_eq!(errors.len(), 1, "{output}");
        assert_eq!(errors[0]["error"]["type"], "stream_truncated");
        assert!(!output.contains("\"type\":\"tool_use\""));
        assert!(!output.contains("event: message_stop"));
        assert!(store
            .latest_assistant_content("provider-t", "session-t")
            .is_none());
    }

    #[test]
    fn blocked_prompt_without_candidates_still_refuses() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"rb\",\"modelVersion\":\"gemini-2.5-pro\",\"promptFeedback\":{\"blockReason\":\"SAFETY\"},\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":4}}\n\n",
        ]);

        assert!(output.contains("Request blocked by Gemini safety filters: SAFETY"));
        assert!(output.contains("\"stop_reason\":\"refusal\""));
        assert!(output.contains("event: message_stop"));
        assert!(!output.contains("event: error"));
    }

    #[test]
    fn inband_error_payload_emits_error_event() {
        let output = collect_stream_output(vec![
            "data: {\"error\":{\"code\":503,\"status\":\"UNAVAILABLE\",\"message\":\"m\"}}\n\n",
        ]);
        let errors = event_payloads(&output, "error");
        assert_eq!(errors.len(), 1, "{output}");
        assert_eq!(errors[0]["error"]["type"], "overloaded_error");
        assert_eq!(errors[0]["error"]["message"], "m");
        assert!(!output.contains("event: message_start"));
        assert!(!output.contains("event: message_stop"));

        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"ri\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
                "data: {\"error\":{\"code\":429,\"status\":\"RESOURCE_EXHAUSTED\",\"message\":\"quota\"}}\n\n",
                "data: {\"responseId\":\"ri\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"partial text\"}]}}]}\n\n",
            ],
            store.clone(),
            "provider-i",
            "session-i",
        );
        let errors = event_payloads(&output, "error");
        assert_eq!(errors.len(), 1, "{output}");
        assert_eq!(errors[0]["error"]["type"], "rate_limit_error");
        assert!(!output.contains(" text"));
        assert!(!output.contains("event: message_stop"));
        assert!(store
            .latest_assistant_content("provider-i", "session-i")
            .is_none());
    }

    #[test]
    fn inband_error_types_map_to_anthropic_errors() {
        assert_eq!(
            gemini_inband_error(&json!({ "code": 429, "message": "slow down" })),
            ("rate_limit_error", "slow down".to_string())
        );
        assert_eq!(
            gemini_inband_error(&json!({ "status": "UNAVAILABLE", "message": "busy" })).0,
            "overloaded_error"
        );
        let (error_type, message) =
            gemini_inband_error(&json!({ "code": 400, "status": "INVALID_ARGUMENT" }));
        assert_eq!(error_type, "api_error");
        assert!(message.contains("INVALID_ARGUMENT"));
    }

    #[test]
    fn transport_error_emits_error_event() {
        let stream = futures::stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from(
                "data: {\"responseId\":\"rx\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}]}\n\n",
            )),
            Err(std::io::Error::other("connection reset")),
        ]);
        let items = futures::executor::block_on(
            create_anthropic_sse_stream_from_gemini(stream, None, None, None, None)
                .collect::<Vec<_>>(),
        );

        assert!(items.iter().all(Result::is_ok));
        let output = items
            .into_iter()
            .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
            .collect::<String>();
        let errors = event_payloads(&output, "error");
        assert_eq!(errors.len(), 1, "{output}");
        assert_eq!(errors[0]["error"]["type"], "stream_error");
        assert!(errors[0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("connection reset"));
        assert!(!output.contains("event: message_stop"));
    }

    #[test]
    fn trailing_usage_only_chunk_updates_usage() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"ru\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hello\"}]}}],\"usageMetadata\":{\"promptTokenCount\":10,\"totalTokenCount\":12}}\n\n",
            "data: {\"responseId\":\"ru\",\"modelVersion\":\"gemini-2.5-pro\",\"usageMetadata\":{\"promptTokenCount\":10,\"candidatesTokenCount\":25,\"totalTokenCount\":35}}\n\n",
        ]);

        let deltas = event_payloads(&output, "message_delta");
        assert_eq!(deltas.len(), 1, "{output}");
        assert_eq!(deltas[0]["delta"]["stop_reason"], "end_turn");
        assert_eq!(deltas[0]["usage"]["output_tokens"], 25);
        assert_eq!(deltas[0]["usage"]["input_tokens"], 10);
    }

    #[test]
    fn malformed_function_call_reports_error() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"rm\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"MALFORMED_FUNCTION_CALL\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":4}}\n\n",
            ],
            store.clone(),
            "provider-m",
            "session-m",
        );

        let errors = event_payloads(&output, "error");
        assert_eq!(errors.len(), 1, "{output}");
        assert_eq!(errors[0]["error"]["type"], "api_error");
        assert!(errors[0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("MALFORMED_FUNCTION_CALL"));
        assert!(!output.contains("event: message_stop"));
        assert!(store
            .latest_assistant_content("provider-m", "session-m")
            .is_none());
    }

    #[test]
    fn other_finish_reason_with_tool_call_maps_to_tool_use() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"ro\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"OTHER\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}}]}}]}\n\n",
        ]);

        assert!(output.contains("\"type\":\"tool_use\""));
        assert!(output.contains("\"stop_reason\":\"tool_use\""), "{output}");
    }

    #[test]
    fn done_sentinel_stops_reading() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"rd\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}]}\n\n",
            "data: [DONE]\n\ndata: {\"responseId\":\"rd\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi there\"}]}}]}\n\n",
            "data: {\"responseId\":\"rd\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi there again\"}]}}]}\n\n",
        ]);

        assert!(output.contains("\"text\":\"Hi\""));
        assert!(!output.contains("there"), "{output}");
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
        assert!(output.contains("event: message_stop"));
    }

    #[test]
    fn converts_text_stream_to_anthropic_sse() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"resp_1\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":10,\"totalTokenCount\":13}}\n\n",
            "data: {\"responseId\":\"resp_1\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hello\"}]}}],\"usageMetadata\":{\"promptTokenCount\":10,\"totalTokenCount\":15}}\n\n",
        ]);

        assert!(output.contains("event: message_start"));
        assert!(output.contains("\"type\":\"text_delta\""));
        assert!(output.contains("\"text\":\"Hel\""));
        assert!(output.contains("\"text\":\"lo\""));
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
        assert!(output.contains("event: message_stop"));
    }

    #[test]
    fn converts_function_call_stream_to_tool_use_events() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"resp_2\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}},\"thoughtSignature\":\"sig-1\"}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":8}}\n\n",
        ]);

        assert!(output.contains("\"type\":\"tool_use\""));
        assert!(output.contains("\"name\":\"get_weather\""));
        assert!(output.contains("\"type\":\"input_json_delta\""));
        assert!(output.contains("\"stop_reason\":\"tool_use\""));
    }

    #[test]
    fn converts_crlf_delimited_stream_to_anthropic_sse() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"resp_3\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\r\n\r\n",
            "data: {\"responseId\":\"resp_3\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hi there\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\r\n\r\n",
        ]);

        assert!(output.contains("event: message_start"));
        assert!(output.contains("\"type\":\"text_delta\""));
        assert!(output.contains("\"text\":\"Hi\""));
        assert!(output.contains("\"text\":\" there\""));
        assert!(output.contains("event: message_stop"));
    }

    #[test]
    fn preserves_utf8_boundaries_when_json_payload_spans_chunks() {
        let payload = json!({
            "responseId": "resp_utf8",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{ "text": "你好，Gemini" }]
                }
            }],
            "usageMetadata": {
                "promptTokenCount": 4,
                "totalTokenCount": 8
            }
        });
        let chunk = format!("data: {}\n\n", serde_json::to_string(&payload).unwrap());
        let split_at = chunk.find("你好").unwrap() + 1;
        let chunk_bytes = chunk.into_bytes();
        let stream = futures::stream::iter([
            Ok::<Bytes, std::io::Error>(Bytes::from(chunk_bytes[..split_at].to_vec())),
            Ok::<Bytes, std::io::Error>(Bytes::from(chunk_bytes[split_at..].to_vec())),
        ]);
        let converted = create_anthropic_sse_stream_from_gemini(stream, None, None, None, None);
        let output = futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<Vec<_>>()
                .join("")
        });

        assert!(output.contains("你好，Gemini"));
        assert!(!output.contains('\u{fffd}'));
    }

    #[test]
    fn stores_full_text_for_shadow_replay_across_delta_chunks() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"resp_4\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
                "data: {\"responseId\":\"resp_4\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"lo\"},{\"text\":\"\",\"thoughtSignature\":\"sig-1\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":8}}\n\n",
            ],
            store.clone(),
            "provider-a",
            "session-1",
        );

        assert!(output.contains("\"text\":\"Hel\""));
        assert!(output.contains("\"text\":\"lo\""));

        let shadow = store
            .latest_assistant_content("provider-a", "session-1")
            .unwrap();
        assert_eq!(shadow["parts"][0]["text"], "Hello");
        assert_eq!(shadow["parts"][0]["thoughtSignature"], "sig-1");

        let second_turn = anthropic_to_gemini_with_shadow(
            json!({
                "messages": [
                    { "role": "user", "content": "Hi" },
                    { "role": "assistant", "content": [{ "type": "text", "text": "Hello" }] },
                    { "role": "user", "content": "Continue" }
                ]
            }),
            Some(store.as_ref()),
            Some("provider-a"),
            Some("session-1"),
        )
        .unwrap();

        assert_eq!(second_turn["contents"][1]["role"], "model");
        assert_eq!(second_turn["contents"][1]["parts"][0]["text"], "Hello");
        assert_eq!(
            second_turn["contents"][1]["parts"][0]["thoughtSignature"],
            "sig-1"
        );
    }

    #[test]
    fn stores_tool_shadow_before_tool_use_events_are_fully_drained() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let chunks = vec![
            "data: {\"responseId\":\"resp_tool_shadow\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"Bash\",\"args\":{\"command\":\"ls -R\"}},\"thoughtSignature\":\"sig-tool-1\"}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":8}}\n\n".to_string(),
        ];
        let stream = futures::stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok::<Bytes, std::io::Error>(Bytes::from(chunk))),
        );
        let mut converted = Box::pin(create_anthropic_sse_stream_from_gemini(
            stream,
            Some(store.clone()),
            Some("provider-a".to_string()),
            Some("session-1".to_string()),
            None,
        ));

        futures::executor::block_on(async {
            while let Some(item) = converted.next().await {
                let event = String::from_utf8(item.unwrap().to_vec()).unwrap();
                if event.contains("\"type\":\"tool_use\"") {
                    break;
                }
            }
        });

        let shadow = store
            .latest_assistant_content("provider-a", "session-1")
            .unwrap();
        assert_eq!(shadow["parts"][0]["functionCall"]["name"], "Bash");
        assert_eq!(shadow["parts"][0]["thoughtSignature"], "sig-tool-1");
    }

    #[test]
    fn rectifies_streamed_tool_call_args_from_tool_schema_hints() {
        let owned_chunks = vec![
            "data: {\"responseId\":\"resp_5\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"Bash\",\"args\":{\"args\":\"git status\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":8}}\n\n".to_string(),
        ];
        let stream = futures::stream::iter(
            owned_chunks
                .into_iter()
                .map(|chunk| Ok::<Bytes, std::io::Error>(Bytes::from(chunk))),
        );
        let hints = super::super::transform_gemini::extract_anthropic_tool_schema_hints(&json!({
            "tools": [{
                "name": "Bash",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "timeout": { "type": "number" }
                    },
                    "required": ["command"]
                }
            }]
        }));
        let converted =
            create_anthropic_sse_stream_from_gemini(stream, None, None, None, Some(hints));
        let output = futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<Vec<_>>()
                .join("")
        });

        assert!(output.contains("\"partial_json\":\"{\\\"command\\\":\\\"git status\\\"}\""));
    }

    #[test]
    fn rectifies_streamed_skill_args_from_nested_parameters() {
        let payload = json!({
            "responseId": "resp_6",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": {
                            "id": "call_1",
                            "name": "Skill",
                            "args": {
                                "name": "git-commit",
                                "parameters": {
                                    "args": ["详细分析内容 编写提交信息 分多次提交代码"]
                                }
                            }
                        }
                    }]
                }
            }],
            "usageMetadata": {
                "promptTokenCount": 5,
                "totalTokenCount": 8
            }
        });
        let owned_chunks = vec![format!(
            "data: {}\n\n",
            serde_json::to_string(&payload).unwrap()
        )];
        let stream = futures::stream::iter(
            owned_chunks
                .into_iter()
                .map(|chunk| Ok::<Bytes, std::io::Error>(Bytes::from(chunk))),
        );
        let hints = super::super::transform_gemini::extract_anthropic_tool_schema_hints(&json!({
            "tools": [{
                "name": "Skill",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "skill": { "type": "string" },
                        "args": { "type": "string" }
                    },
                    "required": ["skill"]
                }
            }]
        }));
        let converted =
            create_anthropic_sse_stream_from_gemini(stream, None, None, None, Some(hints));
        let output = futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<Vec<_>>()
                .join("")
        });

        assert!(output.contains("git-commit"));
        assert!(output.contains("详细分析内容 编写提交信息 分多次提交代码"));
        assert!(!output.contains("\\\"parameters\\\""));
    }

    /// Regression for the P1 finding: when Gemini emits two parallel calls to
    /// the same function without providing ids, both must be surfaced to the
    /// Anthropic client with distinct synthesized ids. The previous
    /// name-based fallback in `merge_tool_call_snapshots` collapsed them into
    /// a single entry, causing silent data loss for the first call.
    #[test]
    fn parallel_same_name_no_id_calls_preserve_both() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r1\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}},{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Osaka\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":8}}\n\n",
        ]);

        let tool_use_start_count = output.matches("\"type\":\"tool_use\"").count();
        assert_eq!(
            tool_use_start_count, 2,
            "both parallel calls must survive merge_tool_call_snapshots"
        );
        // `input_json_delta.partial_json` is a string, so the city keys appear
        // JSON-escaped inside the outer SSE `data:` payload. Match against
        // the raw escape sequences rather than the canonical JSON form.
        assert!(output.contains("Tokyo"));
        assert!(output.contains("Osaka"));
        // Each tool_use must carry a non-empty synthesized id so Claude Code
        // can disambiguate the two tool_result round-trips.
        let synth_count = output.matches("\"id\":\"gemini_synth_").count();
        assert_eq!(synth_count, 2);
    }

    /// When Gemini keeps sending the same no-id functionCall across cumulative
    /// chunks, the synthesized id must stay stable so the Anthropic client
    /// sees a single tool_use block with consistent args updates rather than
    /// duplicates.
    #[test]
    fn no_id_tool_call_reuses_synthesized_id_across_cumulative_chunks() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r2\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
            "data: {\"responseId\":\"r2\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\",\"units\":\"c\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
        ]);

        assert_eq!(output.matches("\"type\":\"tool_use\"").count(), 1);
        assert!(output.contains("\"units\\\":\\\"c\\\""));
    }

    /// Regression for the follow-up Codex P1: some Gemini relays serialize
    /// an absent functionCall id as `"id": ""` rather than omitting the
    /// field. Without a filter, `Some("")` would reach
    /// `merge_tool_call_snapshots`, two parallel no-id calls would match
    /// each other on the empty-string id, and the second would overwrite
    /// the first — silently losing a call. Also the emitted Anthropic
    /// `tool_use.id` would be the empty string, so tool_result
    /// correlation from the Claude client would break.
    #[test]
    fn parallel_empty_string_id_calls_are_treated_as_missing_and_preserved() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r3\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}},{\"functionCall\":{\"id\":\"\",\"name\":\"get_weather\",\"args\":{\"city\":\"Osaka\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":8}}\n\n",
        ]);

        let tool_use_count = output.matches("\"type\":\"tool_use\"").count();
        assert_eq!(
            tool_use_count, 2,
            "both parallel calls must survive even when ids are explicit empty strings"
        );
        assert!(output.contains("Tokyo"));
        assert!(output.contains("Osaka"));
        // No tool_use may emit an empty id — each must get its own
        // synthesized id so tool_result correlation works.
        assert!(
            !output.contains("\"id\":\"\""),
            "empty tool_use id leaked through: {output}"
        );
        let synth_count = output.matches("\"id\":\"gemini_synth_").count();
        assert_eq!(synth_count, 2);
    }

    /// Companion regression: a single-chunk stream whose sole functionCall
    /// carries `"id": ""` must still emit exactly one tool_use with a
    /// synthesized id, not an empty one. This covers the non-parallel
    /// degraded-relay case that the parallel test above subsumes.
    #[test]
    fn single_empty_string_id_tool_call_gets_synthesized_id() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r4\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":3,\"totalTokenCount\":5}}\n\n",
        ]);

        assert_eq!(output.matches("\"type\":\"tool_use\"").count(), 1);
        assert!(!output.contains("\"id\":\"\""));
        assert_eq!(output.matches("\"id\":\"gemini_synth_").count(), 1);
    }

    /// Regression for Codex P1: Gemini's cumulative stream may deliver a
    /// `functionCall` without an id (we synthesize one) and then upgrade
    /// to a genuine id on a later chunk. Without a positional fallback in
    /// the `Some(incoming_id)` branch of `merge_tool_call_snapshots`, the
    /// real id would fail to match the existing synthesized snapshot and
    /// push a second entry — yielding duplicate `tool_use` blocks at
    /// stream end (one synthesized, one real) and breaking tool_result
    /// correlation.
    #[test]
    fn upgraded_real_id_merges_into_existing_synthesized_snapshot() {
        let output = collect_stream_output(vec![
            // Chunk 1: no id -> a `gemini_synth_*` id is assigned.
            "data: {\"responseId\":\"rupg\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
            // Chunk 2: cumulative snapshot upgrades the same call to a
            // real Gemini id. Must merge into the existing slot, not
            // spawn a second snapshot.
            "data: {\"responseId\":\"rupg\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"real_id_abc\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\",\"units\":\"c\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
        ]);

        // Exactly one tool_use block (not two).
        assert_eq!(
            output.matches("\"type\":\"tool_use\"").count(),
            1,
            "id upgrade must merge into the synthesized snapshot, not duplicate it: {output}"
        );
        // The emitted tool_use id is the real Gemini id, not the synthesized one.
        assert!(
            output.contains("\"id\":\"real_id_abc\""),
            "expected real id to win after upgrade: {output}"
        );
        assert!(
            !output.contains("\"id\":\"gemini_synth_"),
            "synthesized id must be dropped when a real id arrives: {output}"
        );
        // Args from the final cumulative snapshot are emitted.
        assert!(output.contains("units"));
    }

    /// Regression for Codex P2: Gemini's cumulative stream may include
    /// `thoughtSignature` on one chunk and omit it on a later cumulative
    /// snapshot of the same call. A blind `tool_call_snapshots[index] =
    /// tool_call` overwrite would drop the signature, so the shadow turn
    /// recorded (and later replayed to Gemini) would miss
    /// `thoughtSignature` and the upstream would reject the follow-up.
    /// `merge_tool_call_snapshots` must retain the prior signature when
    /// the incoming chunk does not carry one.
    #[test]
    fn thought_signature_preserved_when_later_chunk_omits_it() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        collect_stream_output_with_shadow(
            vec![
                // Chunk 1: carries thoughtSignature "sig-keep".
                "data: {\"responseId\":\"rsig\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}},\"thoughtSignature\":\"sig-keep\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
                // Chunk 2: cumulative update for the same call, but
                // thoughtSignature is omitted — common for Gemini's
                // one-shot signature fields.
                "data: {\"responseId\":\"rsig\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\",\"units\":\"c\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
            ],
            store.clone(),
            "provider-sig",
            "session-sig",
        );

        let shadow = store
            .latest_assistant_content("provider-sig", "session-sig")
            .expect("shadow turn must be recorded");
        assert_eq!(shadow["parts"][0]["functionCall"]["id"], "call_1");
        assert_eq!(
            shadow["parts"][0]["thoughtSignature"], "sig-keep",
            "prior thoughtSignature must survive a later chunk that omits it: {shadow}"
        );
    }

    fn call(id: Option<&str>, name: &str, args: Value) -> GeminiToolCallMeta {
        GeminiToolCallMeta::new(id, name, args, None::<String>)
    }

    fn merged(chunks: Vec<Vec<GeminiToolCallMeta>>) -> Vec<GeminiToolCallMeta> {
        let mut snapshots = Vec::new();
        for chunk in chunks {
            merge_tool_call_snapshots(&mut snapshots, chunk);
        }
        snapshots
    }

    #[test]
    fn tool_call_args_extend_table() {
        let cases = [
            (Value::Null, json!({"q": "a"}), true),
            (json!({}), json!({"q": "a"}), true),
            (json!({}), json!({}), true),
            (json!({"q": "a"}), json!({"q": "a"}), true),
            (json!({"q": "a"}), json!({"q": "a", "page": 2}), true),
            (
                json!({"q": "a", "page": 2}),
                json!({"page": 2, "q": "a"}),
                true,
            ),
            (json!({"q": "a"}), json!({"q": "b"}), false),
            (json!({"q": "a"}), json!({"page": 2}), false),
            (json!({"q": "a", "page": 2}), json!({"q": "a"}), false),
            (json!({"q": "a"}), json!({}), false),
            (json!({"q": "a"}), Value::Null, false),
            (
                json!({"q": {"x": 1}}),
                json!({"q": {"x": 1, "y": 2}}),
                false,
            ),
            (json!("text"), json!("text"), true),
            (json!("text"), json!("other"), false),
            (json!([1]), json!([1, 2]), false),
        ];
        for (previous, incoming, expected) in cases {
            assert_eq!(
                tool_call_args_extend(&previous, &incoming),
                expected,
                "previous={previous} incoming={incoming}"
            );
        }
    }

    #[test]
    fn parallel_calls_in_separate_delta_chunks_are_preserved() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"rdelta\",\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"lookup\",\"args\":{\"q\":\"a\"}}}]}}]}\n\n",
                "data: {\"responseId\":\"rdelta\",\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"lookup\",\"args\":{\"q\":\"b\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":9}}\n\n",
            ],
            store.clone(),
            "provider-delta",
            "session-delta",
        );

        let ids = event_payloads(&output, "content_block_start")
            .into_iter()
            .filter(|event| event["content_block"]["type"] == "tool_use")
            .map(|event| event["content_block"]["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2, "{output}");
        assert_ne!(ids[0], ids[1], "{output}");
        assert!(ids.iter().all(|id| is_synthesized_tool_call_id(id)));
        let inputs = event_payloads(&output, "content_block_delta")
            .into_iter()
            .filter(|event| event["delta"]["type"] == "input_json_delta")
            .map(|event| {
                serde_json::from_str::<Value>(event["delta"]["partial_json"].as_str().unwrap())
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(inputs, vec![json!({"q": "a"}), json!({"q": "b"})]);
        assert!(output.contains("\"stop_reason\":\"tool_use\""), "{output}");

        let recorded = store
            .latest_tool_calls("provider-delta", "session-delta")
            .expect("shadow turn must be recorded");
        assert_eq!(
            recorded
                .iter()
                .map(|call| (call.id.clone().unwrap(), call.args.clone()))
                .collect::<Vec<_>>(),
            vec![
                (ids[0].clone(), json!({"q": "a"})),
                (ids[1].clone(), json!({"q": "b"})),
            ]
        );
        let shadow = store
            .latest_assistant_content("provider-delta", "session-delta")
            .unwrap();
        assert_eq!(shadow["parts"].as_array().unwrap().len(), 2, "{shadow}");
    }

    #[test]
    fn different_name_same_position_is_new_call() {
        let snapshots = merged(vec![
            vec![call(None, "lookup", json!({"q": "a"}))],
            vec![call(None, "fetch", json!({"q": "a"}))],
        ]);

        assert_eq!(
            snapshots
                .iter()
                .map(|call| call.name.as_str())
                .collect::<Vec<_>>(),
            vec!["lookup", "fetch"]
        );
        assert_ne!(snapshots[0].id, snapshots[1].id);
        assert!(snapshots
            .iter()
            .all(|call| is_synthesized_tool_call_id(call.id.as_deref().unwrap())));

        // A genuine id upgrade only merges into a snapshot of the same function.
        let snapshots = merged(vec![
            vec![call(None, "lookup", json!({"q": "a"}))],
            vec![call(Some("real_1"), "fetch", json!({"q": "a"}))],
        ]);
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[1].id.as_deref(), Some("real_1"));
    }

    #[test]
    fn cumulative_args_extension_still_merges() {
        let snapshots = merged(vec![
            vec![call(None, "get_weather", json!({"city": "Tokyo"}))],
            vec![call(
                None,
                "get_weather",
                json!({"city": "Tokyo", "units": "c"}),
            )],
        ]);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].args, json!({"city": "Tokyo", "units": "c"}));
        assert!(is_synthesized_tool_call_id(
            snapshots[0].id.as_deref().unwrap()
        ));

        // Cumulative chunks that grow a second parallel call keep both slots.
        let snapshots = merged(vec![
            vec![call(None, "lookup", json!({"q": "a"}))],
            vec![
                call(None, "lookup", json!({"q": "a"})),
                call(None, "lookup", json!({"q": "b"})),
            ],
        ]);
        assert_eq!(
            snapshots
                .iter()
                .map(|call| call.args.clone())
                .collect::<Vec<_>>(),
            vec![json!({"q": "a"}), json!({"q": "b"})]
        );

        // The synthesized -> real id upgrade still merges when args extend.
        let snapshots = merged(vec![
            vec![call(None, "get_weather", json!({"city": "Tokyo"}))],
            vec![call(
                Some("real_1"),
                "get_weather",
                json!({"city": "Tokyo", "units": "c"}),
            )],
        ]);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].id.as_deref(), Some("real_1"));
    }

    #[test]
    fn identical_repeated_snapshot_merges() {
        let first = merged(vec![vec![call(None, "lookup", json!({"q": "a"}))]]);
        let synthesized_id = first[0].id.clone();
        let mut snapshots = first;
        merge_tool_call_snapshots(
            &mut snapshots,
            vec![call(None, "lookup", json!({"q": "a"}))],
        );
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].id, synthesized_id);
        assert_eq!(snapshots[0].args, json!({"q": "a"}));
    }

    #[test]
    fn two_parts_of_one_chunk_never_merge() {
        // The second part extends the first one's args, but both arrived in
        // the same chunk, so they are distinct calls.
        let snapshots = merged(vec![
            vec![call(None, "lookup", json!({"q": "a"}))],
            vec![
                call(None, "lookup", json!({"q": "b"})),
                call(None, "lookup", json!({"q": "b", "page": 2})),
            ],
        ]);
        assert_eq!(
            snapshots
                .iter()
                .map(|call| call.args.clone())
                .collect::<Vec<_>>(),
            vec![
                json!({"q": "a"}),
                json!({"q": "b"}),
                json!({"q": "b", "page": 2})
            ]
        );
    }
}

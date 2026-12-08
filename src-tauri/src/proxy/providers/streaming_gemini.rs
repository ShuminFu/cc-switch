//! Gemini Native streaming conversion module.
//!
//! Converts Gemini `streamGenerateContent?alt=sse` chunks into Anthropic-style
//! SSE events for Claude-compatible clients.

use super::gemini_shadow::{GeminiShadowStore, GeminiToolCallMeta};
use super::transform_gemini::{
    build_anthropic_usage, gemini_finish_notice, is_synthesized_tool_call_id,
    map_gemini_finish_reason, rectify_tool_call_parts, synthesize_tool_call_id,
    AnthropicToolSchemaHints,
};
use crate::proxy::sse::{append_utf8_safe, strip_sse_field, take_sse_block};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// Stop reason for a real SSE stream. A complete JSON body replayed for a
/// streaming request is not a stream that hit EOF and is mapped with
/// [`map_gemini_finish_reason`] directly, like the non-stream converter.
fn map_finish_reason(reason: Option<&str>, has_tool_use: bool, blocked: bool) -> &'static str {
    // The stream ended (EOF) before Gemini sent any finishReason: the output
    // was cut off, so never report it as a successful `end_turn`. The caller
    // only reaches this with visible text; an empty truncated stream is
    // reported as a `stream_truncated` error instead. Gemini delivers complete
    // `functionCall.args`, so tool calls seen before a missing finishReason
    // are still whole calls and stay `tool_use` (shared mapping below).
    if reason.is_none() && !has_tool_use && !blocked {
        return "max_tokens";
    }
    map_gemini_finish_reason(reason, has_tool_use, blocked)
}

/// Map a Gemini (`google.rpc.Status`-shaped) error object to an Anthropic
/// error type. `status` wins when it is a known value; otherwise a numeric
/// HTTP `code` is mapped like the Chat Completions converter does.
fn gemini_error_type(error: &Value) -> &'static str {
    let from_status = match error.get("status").and_then(Value::as_str) {
        Some("RESOURCE_EXHAUSTED") => Some("rate_limit_error"),
        Some("UNAVAILABLE") => Some("overloaded_error"),
        Some("INVALID_ARGUMENT") | Some("FAILED_PRECONDITION") => Some("invalid_request_error"),
        Some("PERMISSION_DENIED") => Some("permission_error"),
        Some("UNAUTHENTICATED") => Some("authentication_error"),
        _ => None,
    };
    if let Some(error_type) = from_status {
        return error_type;
    }

    let code = error.get("code").and_then(|code| {
        code.as_u64().or_else(|| {
            code.as_str()
                .and_then(|code| code.trim().parse::<u64>().ok())
        })
    });
    match code {
        Some(429) => "rate_limit_error",
        Some(401) => "authentication_error",
        Some(403) => "permission_error",
        Some(400) | Some(422) => "invalid_request_error",
        Some(503) | Some(529) => "overloaded_error",
        _ => "api_error",
    }
}

/// Human-readable message for a Gemini error object: `error.message`,
/// prefixed with `error.status` when present.
fn gemini_error_message(error: &Value) -> String {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| serde_json::to_string(error).unwrap_or_default());
    match error
        .get("status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|status| !status.is_empty())
    {
        Some(status) => format!("{status}: {message}"),
        None => message,
    }
}

/// Top-level `error` of a parsed Gemini stream chunk when it reports a real
/// failure: a reportable Chat-style error (see
/// [`super::codex_chat_common::chat_error_is_reportable`]) or an object with a
/// non-empty string `status`. Placeholders such as `null`, `{}` or `false`
/// that some relays attach to every chunk are ignored.
fn extract_gemini_stream_error(chunk: &Value) -> Option<&Value> {
    chunk.get("error").filter(|error| {
        super::codex_chat_common::chat_error_is_reportable(error)
            || error
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| !status.trim().is_empty())
    })
}

fn extract_visible_text(parts: &[Value]) -> String {
    parts
        .iter()
        .filter(|part| part.get("thought").and_then(|value| value.as_bool()) != Some(true))
        .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
        .collect::<String>()
}

fn extract_tool_calls(
    parts: &[Value],
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) -> Vec<GeminiToolCallMeta> {
    let mut rectified_parts = parts.to_vec();
    rectify_tool_call_parts(&mut rectified_parts, tool_schema_hints);

    rectified_parts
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

/// Whether `incoming` is a later snapshot of the call recorded in `existing`:
/// the same function name, and args that only grew. Every top-level key of
/// `existing.args` must be present in `incoming.args` with an equal value or,
/// for strings, a value that starts with the existing one (a cumulative relay
/// growing a string); non-object args must be equal.
///
/// Known limitation: an incremental stream that sends `Read{file_path:"a"}`
/// and then a separate `Read{file_path:"a", offset:10}` at the same position
/// looks like growth and is merged into one call.
fn is_same_call_snapshot(existing: &GeminiToolCallMeta, incoming: &GeminiToolCallMeta) -> bool {
    if existing.name != incoming.name {
        return false;
    }
    match (&existing.args, &incoming.args) {
        (Value::Object(existing_args), Value::Object(incoming_args)) => {
            existing_args.iter().all(|(key, existing_value)| {
                incoming_args.get(key).is_some_and(|incoming_value| {
                    match (existing_value, incoming_value) {
                        (Value::String(existing), Value::String(incoming)) => {
                            incoming.starts_with(existing.as_str())
                        }
                        _ => existing_value == incoming_value,
                    }
                })
            })
        }
        (existing_args, incoming_args) => existing_args == incoming_args,
    }
}

fn merge_tool_call_snapshots(
    tool_call_snapshots: &mut Vec<GeminiToolCallMeta>,
    incoming: Vec<GeminiToolCallMeta>,
) {
    // Gemini chunks may be cumulative snapshots of `content.parts` (some
    // relays resend every part so far) or incremental (the official
    // `streamGenerateContent?alt=sse` sends only the new parts). An incoming
    // entry is therefore mapped back to an existing snapshot only when it
    // describes the same call:
    //
    // 1. If both sides carry a genuine Gemini id, match by id.
    // 2. Otherwise use the snapshot at the same position in `parts`, but only
    //    when it has no genuine id and `is_same_call_snapshot` holds. A
    //    different call at that position (an incremental chunk's new call)
    //    becomes a new snapshot instead of overwriting the earlier one.
    //
    // Positional matching only targets snapshots from earlier chunks: one
    // chunk never carries two snapshots of the same call, so a snapshot that
    // another entry of this chunk created or updated is never a merge target.
    // That is how parallel no-id calls in one chunk stay distinguishable,
    // including identical calls or a same-name call whose args are a superset
    // of its sibling's, in the first chunk or a later one.
    //
    // A previous implementation fell back to matching by `name`, which silently
    // merged two parallel calls to the same function into one entry (losing
    // the first call's args). That fallback is removed here.
    let mut touched_this_chunk: HashSet<usize> = HashSet::new();
    for (position, mut tool_call) in incoming.into_iter().enumerate() {
        // Treat an empty-string id as "missing" throughout this function.
        // `extract_tool_calls` already filters `""` at the source, but upstream
        // callers that build `GeminiToolCallMeta` by hand (tests, future code)
        // could still send `Some("")` — collapsing it here keeps the invariant
        // local to this merge step.
        if tool_call.id.as_deref() == Some("") {
            tool_call.id = None;
        }

        let existing_index = match tool_call.id.as_deref() {
            Some(incoming_id) => tool_call_snapshots
                .iter()
                .position(|existing| existing.id.as_deref() == Some(incoming_id))
                .or_else(|| {
                    // Fallback for the "synth -> real id upgrade" case:
                    // Gemini's cumulative stream may deliver the first chunk
                    // of a tool call without an id (we synthesize one) and
                    // then upgrade it to a genuine id on a later chunk. A
                    // pure id-match would miss the existing synthesized
                    // snapshot and push a second entry, yielding duplicate
                    // `tool_use` content blocks at stream end. If the
                    // same-position slot currently holds a synthesized id
                    // for the same call, merge into it — `or(preserved_id)`
                    // below will keep the real id, dropping the synthesized
                    // one. A different call there is a new snapshot.
                    tool_call_snapshots
                        .get(position)
                        .filter(|_| !touched_this_chunk.contains(&position))
                        .filter(|existing| {
                            matches!(
                                existing.id.as_deref(),
                                Some(id) if is_synthesized_tool_call_id(id)
                            ) && is_same_call_snapshot(existing, &tool_call)
                        })
                        .map(|_| position)
                }),
            None => tool_call_snapshots
                .get(position)
                .filter(|_| !touched_this_chunk.contains(&position))
                .filter(|existing| {
                    // Only merge into a positional match when the prior
                    // snapshot was itself id-less (or we synthesized one).
                    // A snapshot with a genuine Gemini id at this index is
                    // treated as a different call — the incoming entry gets
                    // its own synthesized id below. So is a different call
                    // (another name, or conflicting args) at this index.
                    let mergeable_id = match existing.id.as_deref() {
                        Some(id) => is_synthesized_tool_call_id(id),
                        None => true,
                    };
                    mergeable_id && is_same_call_snapshot(existing, &tool_call)
                })
                .map(|_| position),
        };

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

        let index = match existing_index {
            Some(index) => {
                tool_call_snapshots[index] = tool_call;
                index
            }
            None => {
                tool_call_snapshots.push(tool_call);
                tool_call_snapshots.len() - 1
            }
        };
        touched_this_chunk.insert(index);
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

fn encode_anthropic_error(error_type: &str, message: &str) -> Bytes {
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

/// Re-frame a JSON body (one `GenerateContentResponse`, or a JSON array of
/// them as `streamGenerateContent` returns without `alt=sse`) as SSE `data:`
/// blocks in order, so it runs through the same block loop as a real stream:
/// error chunks, shadow recording and tool-schema hints stay identical. Only
/// the EOF decision differs: a complete body is never treated as cut off.
fn gemini_json_body_as_sse(body: &str) -> Result<String, String> {
    let candidate = crate::proxy::sse::json_document_candidate(body).unwrap_or(body);
    let value: Value = serde_json::from_str(candidate)
        .map_err(|error| format!("Invalid JSON response from Gemini upstream: {error}"))?;
    let chunks = match value {
        Value::Array(chunks) => chunks,
        chunk => vec![chunk],
    };
    Ok(chunks
        .iter()
        .map(|chunk| {
            format!(
                "data: {}\n\n",
                serde_json::to_string(chunk).unwrap_or_default()
            )
        })
        .collect())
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
        let mut latest_finish_message: Option<String> = None;
        let mut blocked_text: Option<String> = None;
        let mut saw_done = false;
        let mut body_mode = crate::proxy::sse::BodyMode::Undecided;
        // Set once a JSON body has been re-framed: the input is a complete
        // document, so the EOF truncation rules below do not apply to it.
        let mut complete_body = false;

        // Append an EOF sentinel so a final SSE event without its trailing blank
        // line is still parsed before the EOF finishReason / truncation decision
        // below. The boolean distinguishes the sentinel from a legitimate empty
        // upstream chunk.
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

                    // A relay that drops `alt=sse` (or ignores streaming)
                    // answers with one JSON body. The first significant byte
                    // decides once; a JSON body is buffered until EOF and then
                    // re-framed as SSE blocks for the loop below.
                    {
                        use crate::proxy::sse::BodyMode;
                        match body_mode.decide(&buffer) {
                            BodyMode::Json if !is_eof => continue,
                            BodyMode::Json => match gemini_json_body_as_sse(&buffer) {
                                Ok(framed) => {
                                    buffer = framed;
                                    complete_body = true;
                                }
                                Err(message) => {
                                    log::warn!("[Gemini] {message}");
                                    yield Ok(encode_anthropic_error("api_error", &message));
                                    return;
                                }
                            },
                            BodyMode::Undecided if !is_eof => continue,
                            BodyMode::Undecided | BodyMode::Sse => {}
                        }
                    }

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
                            saw_done = true;
                            break;
                        }

                        let chunk_json: Value = match serde_json::from_str(&data) {
                            Ok(value) => value,
                            Err(_) => continue,
                        };

                        // An upstream error chunk ends the turn: emit exactly one
                        // Anthropic `error` event and stop. No `message_start`
                        // (when none was sent yet), no `message_delta` /
                        // `message_stop`, and no shadow turn, because the client
                        // does not keep a message for a failed request.
                        if let Some(error) = extract_gemini_stream_error(&chunk_json) {
                            let error_type = gemini_error_type(error);
                            let message = gemini_error_message(error);
                            log::warn!("[Gemini] upstream stream error ({error_type}): {message}");
                            yield Ok(encode_anthropic_error(error_type, &message));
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
                        if latest_usage.is_none() {
                            latest_usage = chunk_json.get("usageMetadata").cloned();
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
                            if let Some(message) = candidate.get("finishMessage").and_then(|value| value.as_str()) {
                                latest_finish_message = Some(message.to_string());
                            }
                            if let Some(usage) = chunk_json.get("usageMetadata") {
                                latest_usage = Some(usage.clone());
                            }
                            if let Some(parts) = candidate
                                .get("content")
                                .and_then(|value| value.get("parts"))
                                .and_then(|value| value.as_array())
                            {
                                let mut rectified_parts = parts.clone();
                                rectify_tool_call_parts(&mut rectified_parts, tool_schema_hints.as_ref());
                                if let Some(signature) = extract_text_thought_signature(parts) {
                                    text_thought_signature = Some(signature);
                                }
                                merge_tool_call_snapshots(
                                    &mut tool_call_snapshots,
                                    extract_tool_calls(&rectified_parts, tool_schema_hints.as_ref()),
                                );
                                let visible_text = extract_visible_text(&rectified_parts);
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

                    // `[DONE]` ends processing: later input (including an
                    // unterminated tail flushed at EOF) is ignored.
                    if saw_done {
                        break;
                    }
                }
                Err(error) => {
                    // Surface transport failures as an Anthropic `error` event
                    // instead of aborting the client body. Returning here also
                    // skips the shadow turn and the success terminal events.
                    log::error!("[Gemini] stream error: {error}");
                    yield Ok(encode_anthropic_error(
                        "stream_error",
                        &format!("Stream error: {error}"),
                    ));
                    return;
                }
            }
        }

        // EOF without any finishReason, without visible text, without tool
        // calls and without a prompt block: the upstream produced nothing
        // usable. Report a truncation error instead of an empty successful
        // message (and record no shadow turn). Text-only truncation of a real
        // stream falls through and finishes as `max_tokens` via
        // `map_finish_reason`.
        //
        // A complete JSON body in this state is not cut off, but it carries
        // nothing usable either. It deliberately gets the same error (an empty
        // `end_turn` would make the client stop silently), with a message
        // that describes the JSON body instead of a cut-off stream.
        if latest_finish_reason.is_none()
            && blocked_text.is_none()
            && accumulated_text.is_empty()
            && tool_call_snapshots.is_empty()
        {
            let message = if complete_body {
                "Gemini returned a JSON response without a finishReason or any content"
            } else {
                "Gemini stream ended before a finishReason was received and produced no content"
            };
            log::warn!("[Gemini] {message}");
            yield Ok(encode_anthropic_error("stream_truncated", message));
            return;
        }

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

        // A tool-call failure (MALFORMED_FUNCTION_CALL, ...) with no other
        // visible content is surfaced as a notice through the same text block
        // as `blocked_text`. It is kept separate so the stop reason stays
        // `end_turn` (only a prompt block maps to `refusal`).
        let notice_text = if accumulated_text.is_empty()
            && blocked_text.is_none()
            && tool_call_snapshots.is_empty()
        {
            gemini_finish_notice(
                latest_finish_reason.as_deref(),
                latest_finish_message.as_deref(),
            )
        } else {
            None
        };

        if accumulated_text.is_empty() {
            if let Some(fallback_text) = blocked_text.clone().or_else(|| notice_text.clone()) {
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
                        "text": fallback_text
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
                blocked_text.as_deref().or(notice_text.as_deref())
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
        //   1. Gemini chunks may be cumulative snapshots of `content.parts`
        //      (some relays) or incremental (the official
        //      `streamGenerateContent?alt=sse`), and a cumulative relay can
        //      still grow a call's args on a later chunk (see
        //      `merge_tool_call_snapshots`). Emitting a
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

        // A complete JSON body is a finished response: without a finishReason
        // it ends the turn normally, like the non-stream converter and the
        // Chat JSON replay. Only a real stream applies the EOF truncation rule.
        let stop_reason = if complete_body {
            map_gemini_finish_reason(
                latest_finish_reason.as_deref(),
                !tool_calls.is_empty(),
                blocked_text.is_some(),
            )
        } else {
            map_finish_reason(
                latest_finish_reason.as_deref(),
                !tool_calls.is_empty(),
                blocked_text.is_some(),
            )
        };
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
    use crate::proxy::providers::anthropic_sse_contract::assert_anthropic_sse_contract;
    use crate::proxy::providers::gemini_shadow::GeminiShadowStore;
    use crate::proxy::providers::transform_gemini::anthropic_to_gemini_with_shadow;
    use std::sync::Arc;

    /// Convert `chunks` and assert the Anthropic SSE protocol contract.
    fn collect_stream_output(chunks: Vec<&str>) -> String {
        let output = collect_stream_output_unchecked(chunks);
        assert_anthropic_sse_contract(&output);
        output
    }

    /// Like [`collect_stream_output`] but without the contract check. Only for
    /// tests that pin a known protocol violation; each use must carry a
    /// `KNOWN VIOLATION: fixed by PROXYXFORM-NN` comment.
    fn collect_stream_output_unchecked(chunks: Vec<&str>) -> String {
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
        let output = futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
                .collect::<Vec<_>>()
                .join("")
        });
        assert_anthropic_sse_contract(&output);
        output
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

    #[test]
    fn scenario_gemini_parallel_calls_without_ids() {
        // Contract-only scenario: the helper asserts the protocol shape.
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"rp\",\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Checking both.\"}]}}],\"usageMetadata\":{\"promptTokenCount\":12,\"totalTokenCount\":15}}\n\n",
            "data: {\"responseId\":\"rp\",\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}},{\"functionCall\":{\"name\":\"get_time\",\"args\":{\"tz\":\"JST\"}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":12,\"candidatesTokenCount\":9,\"totalTokenCount\":21}}\n\n",
        ]);

        assert_eq!(output.matches("\"type\":\"tool_use\"").count(), 2);
        assert!(output.contains("\"stop_reason\":\"tool_use\""));
    }

    #[test]
    fn scenario_gemini_prompt_block() {
        // Contract-only scenario: the helper asserts the protocol shape.
        let output = collect_stream_output(vec![
            "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"},\"usageMetadata\":{\"promptTokenCount\":7,\"totalTokenCount\":7},\"modelVersion\":\"gemini-2.5-pro\",\"responseId\":\"rb\"}\n\n",
        ]);

        assert!(output.contains("Request blocked by Gemini safety filters: SAFETY"));
        assert!(output.contains("event: message_stop"));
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

    // ------------------------------------------------------------------
    // PROXYXFORM-22: incremental chunks must not overwrite earlier calls.
    // ------------------------------------------------------------------

    /// One Gemini SSE chunk whose candidate carries the given parts.
    fn gemini_parts_chunk(parts: Value, finish: bool) -> String {
        let mut candidate = json!({ "content": { "role": "model", "parts": parts } });
        if finish {
            candidate["finishReason"] = json!("STOP");
        }
        let chunk = json!({
            "responseId": "resp_calls",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [candidate],
            "usageMetadata": { "promptTokenCount": 4, "totalTokenCount": 9 }
        });
        format!("data: {}\n\n", serde_json::to_string(&chunk).unwrap())
    }

    fn function_call(id: Option<&str>, name: &str, args: Value) -> Value {
        let mut call = json!({ "name": name, "args": args });
        if let Some(id) = id {
            call["id"] = json!(id);
        }
        json!({ "functionCall": call })
    }

    /// `(id, name, input)` of every emitted tool_use block, in order.
    fn emitted_tool_uses(output: &str) -> Vec<(String, String, Value)> {
        let events = parse_events(output);
        let mut tool_uses = Vec::new();
        for (index, (_, data)) in events.iter().enumerate() {
            if data["type"] != "content_block_start" || data["content_block"]["type"] != "tool_use"
            {
                continue;
            }
            let block_index = data["index"].clone();
            let input_json: String = events[index + 1..]
                .iter()
                .take_while(|(_, event)| event["type"] != "content_block_stop")
                .filter(|(_, event)| event["index"] == block_index)
                .filter_map(|(_, event)| event["delta"]["partial_json"].as_str())
                .collect();
            tool_uses.push((
                data["content_block"]["id"].as_str().unwrap().to_string(),
                data["content_block"]["name"].as_str().unwrap().to_string(),
                serde_json::from_str(&input_json).unwrap(),
            ));
        }
        tool_uses
    }

    #[test]
    fn is_same_call_snapshot_cases() {
        let call = |name: &str, args: Value| {
            GeminiToolCallMeta::new(None::<String>, name, args, None::<String>)
        };
        let same = |a: GeminiToolCallMeta, b: GeminiToolCallMeta| is_same_call_snapshot(&a, &b);

        assert!(same(call("f", json!({"a": 1})), call("f", json!({"a": 1}))));
        assert!(same(
            call("f", json!({"a": 1})),
            call("f", json!({"a": 1, "b": 2}))
        ));
        assert!(same(
            call("f", json!({"q": "ab"})),
            call("f", json!({"q": "abc"}))
        ));
        assert!(same(call("f", json!({})), call("f", json!({"a": 1}))));
        assert!(same(call("f", json!([1])), call("f", json!([1]))));

        assert!(!same(
            call("f", json!({"a": 1})),
            call("g", json!({"a": 1}))
        ));
        assert!(!same(
            call("f", json!({"a": 1})),
            call("f", json!({"a": 2}))
        ));
        assert!(!same(
            call("f", json!({"a": 1})),
            call("f", json!({"b": 1}))
        ));
        assert!(!same(
            call("f", json!({"q": "abc"})),
            call("f", json!({"q": "ab"}))
        ));
        assert!(!same(
            call("f", json!({"q": "a"})),
            call("f", json!({"q": "b"}))
        ));
        assert!(!same(
            call("f", json!({"n": {"a": 1}})),
            call("f", json!({"n": {"a": 1, "b": 2}}))
        ));
        assert!(!same(call("f", json!([1])), call("f", json!([1, 2]))));
        assert!(!same(call("f", json!({"a": 1})), call("f", json!("a"))));
    }

    #[test]
    fn incremental_no_id_calls_in_separate_chunks_are_both_kept() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let first = gemini_parts_chunk(
            json!([function_call(None, "get_weather", json!({"city": "Tokyo"}))]),
            false,
        );
        let second = gemini_parts_chunk(
            json!([function_call(None, "read_file", json!({"path": "a.rs"}))]),
            true,
        );
        let output =
            collect_stream_output_with_shadow(vec![&first, &second], store.clone(), "p22", "s22");

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 2, "{output}");
        assert_ne!(tool_uses[0].0, tool_uses[1].0);
        assert_eq!(tool_uses[0].1, "get_weather");
        assert_eq!(tool_uses[0].2, json!({"city": "Tokyo"}));
        assert_eq!(tool_uses[1].1, "read_file");
        assert_eq!(tool_uses[1].2, json!({"path": "a.rs"}));
        assert!(output.contains("\"stop_reason\":\"tool_use\""));

        let shadow_calls = store.latest_tool_calls("p22", "s22").unwrap();
        assert_eq!(shadow_calls.len(), 2);
        assert_eq!(shadow_calls[0].name, "get_weather");
        assert_eq!(shadow_calls[1].name, "read_file");
        assert_eq!(shadow_calls[0].id.as_deref(), Some(tool_uses[0].0.as_str()));
        assert_eq!(shadow_calls[1].id.as_deref(), Some(tool_uses[1].0.as_str()));
        let shadow = store.latest_assistant_content("p22", "s22").unwrap();
        assert_eq!(shadow["parts"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn incremental_same_name_conflicting_args_are_both_kept() {
        let output = collect_stream_output(vec![
            &gemini_parts_chunk(
                json!([function_call(None, "Read", json!({"file_path": "a"}))]),
                false,
            ),
            &gemini_parts_chunk(
                json!([function_call(None, "Read", json!({"file_path": "b"}))]),
                true,
            ),
        ]);

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 2, "{output}");
        assert_ne!(tool_uses[0].0, tool_uses[1].0);
        assert_eq!(tool_uses[0].2, json!({"file_path": "a"}));
        assert_eq!(tool_uses[1].2, json!({"file_path": "b"}));
    }

    #[test]
    fn cumulative_string_arg_growth_merges() {
        for (first, last) in [
            (
                json!({"city": "Tokyo"}),
                json!({"city": "Tokyo", "units": "c"}),
            ),
            (json!({"q": "ab"}), json!({"q": "abc"})),
        ] {
            let output = collect_stream_output(vec![
                &gemini_parts_chunk(json!([function_call(None, "search", first.clone())]), false),
                &gemini_parts_chunk(json!([function_call(None, "search", last.clone())]), true),
            ]);

            let tool_uses = emitted_tool_uses(&output);
            assert_eq!(tool_uses.len(), 1, "{first} -> {last}: {output}");
            assert_eq!(tool_uses[0].2, last);
            assert!(tool_uses[0].0.starts_with("gemini_synth_"));
        }
    }

    /// Documented limitation of the same-call check: a separate incremental
    /// call whose args are a superset of the previous call at the same
    /// position is indistinguishable from cumulative growth and is merged.
    #[test]
    fn superset_args_same_name_merge_is_documented_limitation() {
        let output = collect_stream_output(vec![
            &gemini_parts_chunk(
                json!([function_call(None, "Read", json!({"file_path": "a"}))]),
                false,
            ),
            &gemini_parts_chunk(
                json!([function_call(
                    None,
                    "Read",
                    json!({"file_path": "a", "offset": 10})
                )]),
                true,
            ),
        ]);

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 1, "{output}");
        assert_eq!(tool_uses[0].2, json!({"file_path": "a", "offset": 10}));
    }

    #[test]
    fn upgrade_to_real_id_requires_same_name() {
        let output = collect_stream_output(vec![
            &gemini_parts_chunk(
                json!([function_call(None, "get_weather", json!({"city": "Tokyo"}))]),
                false,
            ),
            &gemini_parts_chunk(
                json!([function_call(
                    Some("call_real"),
                    "read_file",
                    json!({"path": "a.rs"})
                )]),
                true,
            ),
        ]);

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 2, "{output}");
        assert!(tool_uses[0].0.starts_with("gemini_synth_"));
        assert_eq!(tool_uses[0].1, "get_weather");
        assert_eq!(tool_uses[1].0, "call_real");
        assert_eq!(tool_uses[1].1, "read_file");

        // Conflicting args under the same name do not upgrade either.
        let output = collect_stream_output(vec![
            &gemini_parts_chunk(
                json!([function_call(None, "Read", json!({"file_path": "a"}))]),
                false,
            ),
            &gemini_parts_chunk(
                json!([function_call(
                    Some("call_b"),
                    "Read",
                    json!({"file_path": "b"})
                )]),
                true,
            ),
        ]);
        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 2, "{output}");
        assert_eq!(tool_uses[0].2, json!({"file_path": "a"}));
        assert_eq!(tool_uses[1].0, "call_b");
    }

    /// Two parallel no-id calls in a later incremental chunk stay two calls
    /// even when the second is a same-name superset of the first: one chunk
    /// never carries two snapshots of the same call, so the first entry's new
    /// snapshot must not become the merge target of its sibling.
    #[test]
    fn later_chunk_parallel_same_name_superset_calls_are_both_kept() {
        let grep = || function_call(None, "Grep", json!({"pattern": "foo"}));
        let grep_src = || function_call(None, "Grep", json!({"pattern": "foo", "path": "src"}));
        let bash = || function_call(None, "Bash", json!({"command": "ls"}));

        // Control: the same pair in the first chunk.
        let control =
            collect_stream_output(vec![&gemini_parts_chunk(json!([grep(), grep_src()]), true)]);
        assert_eq!(emitted_tool_uses(&control).len(), 2, "{control}");

        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let first = gemini_parts_chunk(json!([bash()]), false);
        let second = gemini_parts_chunk(json!([grep(), grep_src()]), true);
        let output =
            collect_stream_output_with_shadow(vec![&first, &second], store.clone(), "pp", "sp");

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 3, "{output}");
        assert_eq!(tool_uses[0].1, "Bash");
        assert_eq!(tool_uses[1].2, json!({"pattern": "foo"}));
        assert_eq!(tool_uses[2].2, json!({"pattern": "foo", "path": "src"}));
        let ids: HashSet<&str> = tool_uses.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(ids.len(), 3, "{output}");

        let shadow_calls = store.latest_tool_calls("pp", "sp").unwrap();
        assert_eq!(shadow_calls.len(), 3);
        assert_eq!(shadow_calls[1].args, json!({"pattern": "foo"}));
        assert_eq!(
            shadow_calls[2].args,
            json!({"pattern": "foo", "path": "src"})
        );

        // A cumulative relay sending the same calls still maps each re-sent
        // entry onto its earlier snapshot, including string-arg growth.
        let output = collect_stream_output(vec![
            &gemini_parts_chunk(json!([bash()]), false),
            &gemini_parts_chunk(json!([bash(), grep(), grep_src()]), false),
            &gemini_parts_chunk(
                json!([
                    bash(),
                    grep(),
                    function_call(None, "Grep", json!({"pattern": "foo", "path": "src/lib"})),
                ]),
                true,
            ),
        ]);
        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 3, "{output}");
        assert_eq!(tool_uses[1].2, json!({"pattern": "foo"}));
        assert_eq!(tool_uses[2].2, json!({"pattern": "foo", "path": "src/lib"}));
    }

    #[test]
    fn later_chunk_identical_parallel_calls_are_both_kept() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let first = gemini_parts_chunk(
            json!([function_call(None, "Bash", json!({"command": "ls"}))]),
            false,
        );
        let second = gemini_parts_chunk(
            json!([
                function_call(None, "Read", json!({"file_path": "a"})),
                function_call(None, "Read", json!({"file_path": "a"})),
            ]),
            true,
        );
        let output =
            collect_stream_output_with_shadow(vec![&first, &second], store.clone(), "pi", "si");

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 3, "{output}");
        assert_ne!(tool_uses[1].0, tool_uses[2].0);
        assert_eq!(tool_uses[1].2, json!({"file_path": "a"}));
        assert_eq!(tool_uses[2].2, json!({"file_path": "a"}));
        assert_eq!(store.latest_tool_calls("pi", "si").unwrap().len(), 3);
    }

    /// The synthesized-to-real-id upgrade also only targets snapshots from
    /// earlier chunks: a later chunk carrying a no-id call and then a
    /// real-id call to the same function keeps both, instead of upgrading
    /// the sibling snapshot pushed for the first entry of the same chunk.
    #[test]
    fn later_chunk_real_id_sibling_is_not_merged_into_synthesized_sibling() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let first = gemini_parts_chunk(
            json!([function_call(None, "Bash", json!({"command": "ls"}))]),
            false,
        );
        let second = gemini_parts_chunk(
            json!([
                function_call(None, "Grep", json!({"pattern": "foo"})),
                function_call(Some("call_g2"), "Grep", json!({"pattern": "foo"})),
            ]),
            true,
        );
        let output =
            collect_stream_output_with_shadow(vec![&first, &second], store.clone(), "pm", "sm");

        let tool_uses = emitted_tool_uses(&output);
        assert_eq!(tool_uses.len(), 3, "{output}");
        assert_eq!(tool_uses[0].1, "Bash");
        assert!(
            is_synthesized_tool_call_id(&tool_uses[1].0),
            "{}",
            tool_uses[1].0
        );
        assert_eq!(tool_uses[1].2, json!({"pattern": "foo"}));
        assert_eq!(tool_uses[2].0, "call_g2");
        assert_eq!(tool_uses[2].2, json!({"pattern": "foo"}));
        assert_eq!(store.latest_tool_calls("pm", "sm").unwrap().len(), 3);
    }

    // ------------------------------------------------------------------
    // FU-06: a JSON body (relay dropped `alt=sse`) is re-framed as SSE.
    // ------------------------------------------------------------------

    fn gemini_json_chunk(text: &str, finish: Option<&str>, total_tokens: u64) -> Value {
        let mut candidate = json!({ "content": { "parts": [{ "text": text }] } });
        if let Some(finish) = finish {
            candidate["finishReason"] = json!(finish);
        }
        json!({
            "responseId": "resp_json",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [candidate],
            "usageMetadata": { "promptTokenCount": 5, "totalTokenCount": total_tokens }
        })
    }

    fn as_sse(chunks: &[Value]) -> String {
        chunks
            .iter()
            .map(|chunk| format!("data: {}\n\n", serde_json::to_string(chunk).unwrap()))
            .collect()
    }

    #[test]
    fn json_object_body_matches_sse_output() {
        let chunk = json!({
            "responseId": "resp_json",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": { "parts": [
                    { "text": "Checking the weather." },
                    {
                        "functionCall": { "id": "call_1", "name": "get_weather", "args": { "city": "Tokyo" } },
                        "thoughtSignature": "sig-1"
                    }
                ] }
            }],
            "usageMetadata": { "promptTokenCount": 5, "totalTokenCount": 9 }
        });
        let expected =
            collect_items_all_ok(ok_chunks(&[&as_sse(std::slice::from_ref(&chunk))]), None);
        assert!(expected.contains("\"type\":\"tool_use\""));
        assert!(expected.contains("\"stop_reason\":\"tool_use\""));

        let compact = serde_json::to_string(&chunk).unwrap();
        assert_eq!(collect_items_all_ok(ok_chunks(&[&compact]), None), expected);

        // Pretty-printed (with blank lines that look like SSE separators),
        // split across chunks and preceded by a whitespace-only chunk.
        let pretty = serde_json::to_string_pretty(&chunk)
            .unwrap()
            .replace(",\n", ",\n\n");
        assert!(pretty.contains("\n\n"));
        let (head, tail) = pretty.split_at(pretty.len() / 2);
        assert_eq!(
            collect_items_all_ok(ok_chunks(&["\u{feff}\n", " \n\n", head, tail]), None),
            expected
        );

        // An error envelope still maps like an SSE error chunk.
        let output = collect_items_all_ok(
            ok_chunks(&[
                "{\"error\":{\"code\":429,\"message\":\"x\",\"status\":\"RESOURCE_EXHAUSTED\"}}",
            ]),
            None,
        );
        let events = parse_events(&output);
        assert_eq!(event_names(&events), vec!["error"]);
        assert_eq!(events[0].1["error"]["type"], "rate_limit_error");

        // Unparseable JSON is one api_error; an empty body stays stream_truncated.
        let output = collect_items_all_ok(ok_chunks(&["{\"candidates\": ["]), None);
        let events = parse_events(&output);
        assert_eq!(event_names(&events), vec!["error"]);
        assert_eq!(events[0].1["error"]["type"], "api_error");
        let output = collect_items_all_ok(ok_chunks(&["", " \n"]), None);
        let events = parse_events(&output);
        assert_eq!(event_names(&events), vec!["error"]);
        assert_eq!(events[0].1["error"]["type"], "stream_truncated");
    }

    #[test]
    fn json_array_body_records_one_shadow_turn() {
        let chunks = [
            gemini_json_chunk("Hel", None, 6),
            gemini_json_chunk("lo", Some("STOP"), 8),
        ];

        let sse_store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let expected = collect_items_all_ok(
            ok_chunks(&[&as_sse(&chunks)]),
            Some((sse_store.clone(), "provider-json", "session-sse")),
        );
        assert!(expected.contains("\"text\":\"Hel\""));
        assert!(expected.contains("\"text\":\"lo\""));

        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let body = serde_json::to_string_pretty(&json!(chunks)).unwrap();
        let (head, tail) = body.split_at(body.len() / 3);
        let output = collect_items_all_ok(
            ok_chunks(&[head, tail]),
            Some((store.clone(), "provider-json", "session-json")),
        );
        assert_eq!(output, expected);

        let session = store
            .get_session("provider-json", "session-json")
            .expect("shadow turn must be recorded");
        assert_eq!(session.turns.len(), 1);
        assert_eq!(
            session.turns[0].assistant_content["parts"][0]["text"],
            "Hello"
        );
        assert_eq!(
            session.turns[0].assistant_content,
            sse_store
                .latest_assistant_content("provider-json", "session-sse")
                .unwrap()
        );
    }

    /// A JSON body is a complete document, not a stream cut off at EOF: a
    /// missing finishReason ends the turn like the non-stream converter
    /// (`end_turn`, or `tool_use` with tool calls), while the SSE form of the
    /// same input keeps the EOF truncation rule (`max_tokens`).
    #[test]
    fn json_body_without_finish_reason_ends_like_non_stream() {
        use crate::proxy::providers::transform_gemini::gemini_to_anthropic;

        let stop_reason = |output: &str| {
            parse_events(output)
                .into_iter()
                .find(|(name, _)| name == "message_delta")
                .map(|(_, data)| data["delta"]["stop_reason"].clone())
                .unwrap_or_else(|| panic!("message_delta expected: {output}"))
        };

        // Text without finishReason: one object, and an array whose chunks
        // never carry one.
        let chunk = gemini_json_chunk("hi", None, 7);
        assert_eq!(
            gemini_to_anthropic(chunk.clone()).unwrap()["stop_reason"],
            "end_turn"
        );
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[&serde_json::to_string(&chunk).unwrap()]),
            Some((store.clone(), "provider-nf", "session-nf")),
        );
        assert!(output.contains("\"text\":\"hi\""), "{output}");
        assert_eq!(stop_reason(&output), "end_turn", "{output}");
        assert_eq!(
            store.latest_assistant_content("provider-nf", "session-nf"),
            Some(json!({ "parts": [{ "text": "hi" }] }))
        );

        let chunks = [
            gemini_json_chunk("Hel", None, 6),
            gemini_json_chunk("lo", None, 8),
        ];
        let output = collect_items_all_ok(
            ok_chunks(&[&serde_json::to_string(&json!(chunks)).unwrap()]),
            None,
        );
        assert_eq!(stop_reason(&output), "end_turn", "{output}");

        // The SSE form of the same input is a stream that hit EOF.
        let output = collect_items_all_ok(ok_chunks(&[&as_sse(&[chunk])]), None);
        assert_eq!(stop_reason(&output), "max_tokens", "{output}");
        let output = collect_items_all_ok(ok_chunks(&[&as_sse(&chunks)]), None);
        assert_eq!(stop_reason(&output), "max_tokens", "{output}");

        // A tool call without finishReason is `tool_use` on every path.
        let tool_body = json!({
            "responseId": "resp_json",
            "candidates": [{ "content": { "parts": [
                { "functionCall": { "id": "call_1", "name": "get_weather", "args": { "city": "Tokyo" } } }
            ] } }]
        });
        assert_eq!(
            gemini_to_anthropic(tool_body.clone()).unwrap()["stop_reason"],
            "tool_use"
        );
        let output = collect_items_all_ok(
            ok_chunks(&[&serde_json::to_string(&tool_body).unwrap()]),
            None,
        );
        assert_eq!(stop_reason(&output), "tool_use", "{output}");

        // A prompt block without finishReason stays a refusal.
        let blocked_body = json!({ "promptFeedback": { "blockReason": "SAFETY" } });
        let output = collect_items_all_ok(
            ok_chunks(&[&serde_json::to_string(&blocked_body).unwrap()]),
            None,
        );
        assert_eq!(stop_reason(&output), "refusal", "{output}");

        // A JSON body with no content and no finishReason carries nothing
        // usable: deliberately one error (never an empty successful message)
        // whose text describes the JSON body, not a cut-off stream.
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let empty = json!({ "candidates": [{ "content": { "parts": [] } }] });
        let output = collect_items_all_ok(
            ok_chunks(&[&serde_json::to_string(&empty).unwrap()]),
            Some((store.clone(), "provider-ne", "session-ne")),
        );
        let events = parse_events(&output);
        let names = event_names(&events);
        assert_eq!(names.last(), Some(&"error"), "{output}");
        assert!(!names.contains(&"message_delta"), "{output}");
        let error = &events.last().unwrap().1["error"];
        assert_eq!(error["type"], "stream_truncated");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("JSON response"), "{message}");
        assert!(!message.contains("stream ended"), "{message}");
        assert!(store
            .latest_assistant_content("provider-ne", "session-ne")
            .is_none());
    }

    // ------------------------------------------------------------------
    // Terminal-state handling: upstream error chunks, transport errors and
    // streams that end without a finishReason.
    // ------------------------------------------------------------------

    /// Drive the converter over raw stream items, assert that every emitted
    /// item is `Ok` (the converter must never abort the client body), and
    /// assert the Anthropic SSE protocol contract on the joined output.
    fn collect_items_all_ok(
        items: Vec<Result<Bytes, std::io::Error>>,
        shadow: Option<(Arc<GeminiShadowStore>, &str, &str)>,
    ) -> String {
        let (store, provider_id, session_id) = match shadow {
            Some((store, provider_id, session_id)) => (
                Some(store),
                Some(provider_id.to_string()),
                Some(session_id.to_string()),
            ),
            None => (None, None, None),
        };
        let stream = futures::stream::iter(items);
        let converted =
            create_anthropic_sse_stream_from_gemini(stream, store, provider_id, session_id, None);
        let output = futures::executor::block_on(async move {
            converted
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .map(|item| {
                    // The contract checker parses text and cannot see an `Err`
                    // item, so the never-abort guarantee is checked here.
                    let bytes = item.expect("converter must only yield Ok items");
                    String::from_utf8(bytes.to_vec()).unwrap()
                })
                .collect::<Vec<_>>()
                .join("")
        });
        assert_anthropic_sse_contract(&output);
        output
    }

    fn ok_chunks(chunks: &[&str]) -> Vec<Result<Bytes, std::io::Error>> {
        chunks
            .iter()
            .map(|chunk| Ok(Bytes::from(chunk.to_string())))
            .collect()
    }

    /// Parse the converter output into `(event_name, data)` pairs. The protocol
    /// contract itself is asserted by the collecting helpers.
    fn parse_events(output: &str) -> Vec<(String, Value)> {
        output
            .split("\n\n")
            .filter(|block| !block.trim().is_empty())
            .map(|block| {
                let mut event_name = String::new();
                let mut data = Value::Null;
                for line in block.lines() {
                    if let Some(name) = line.strip_prefix("event: ") {
                        event_name = name.to_string();
                    } else if let Some(payload) = line.strip_prefix("data: ") {
                        data = serde_json::from_str(payload).unwrap();
                    }
                }
                (event_name, data)
            })
            .collect()
    }

    fn event_names(events: &[(String, Value)]) -> Vec<&str> {
        events.iter().map(|(name, _)| name.as_str()).collect()
    }

    const TEXT_CHUNK_NO_FINISH: &str = "data: {\"responseId\":\"resp_t\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Partial answer\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":7}}\n\n";

    #[test]
    fn error_chunk_emits_anthropic_error_without_success_events() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                TEXT_CHUNK_NO_FINISH,
                "data: {\"error\":{\"code\":429,\"message\":\"Quota exceeded\",\"status\":\"RESOURCE_EXHAUSTED\"}}\n\n",
            ]),
            None,
        );
        let events = parse_events(&output);
        let names = event_names(&events);

        assert_eq!(names.iter().filter(|name| **name == "error").count(), 1);
        assert_eq!(
            names.last(),
            Some(&"error"),
            "error must be last: {names:?}"
        );
        assert!(!names.contains(&"message_delta"));
        assert!(!names.contains(&"message_stop"));

        let (_, error) = events.last().unwrap();
        assert_eq!(error["type"], "error");
        assert_eq!(error["error"]["type"], "rate_limit_error");
        assert_eq!(
            error["error"]["message"],
            "RESOURCE_EXHAUSTED: Quota exceeded"
        );
    }

    #[test]
    fn error_chunk_before_content_emits_no_message_start() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"error\":{\"code\":503,\"message\":\"The model is overloaded.\",\"status\":\"UNAVAILABLE\"}}\n\n",
            ]),
            None,
        );
        let events = parse_events(&output);

        assert_eq!(event_names(&events), vec!["error"]);
        assert_eq!(events[0].1["error"]["type"], "overloaded_error");
        assert_eq!(
            events[0].1["error"]["message"],
            "UNAVAILABLE: The model is overloaded."
        );
    }

    #[test]
    fn error_chunk_does_not_record_shadow_turn() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[
                TEXT_CHUNK_NO_FINISH,
                "data: {\"error\":{\"code\":500,\"message\":\"Internal error\",\"status\":\"INTERNAL\"}}\n\n",
            ]),
            Some((store.clone(), "provider-err", "session-err")),
        );

        assert!(output.contains("event: error"));
        assert!(
            store
                .latest_assistant_content("provider-err", "session-err")
                .is_none(),
            "a failed turn must not be recorded as a shadow turn"
        );
    }

    #[test]
    fn error_status_and_numeric_code_map_to_anthropic_error_types() {
        let cases = [
            (json!({"status": "RESOURCE_EXHAUSTED"}), "rate_limit_error"),
            (json!({"status": "UNAVAILABLE"}), "overloaded_error"),
            (
                json!({"status": "INVALID_ARGUMENT"}),
                "invalid_request_error",
            ),
            (
                json!({"status": "FAILED_PRECONDITION"}),
                "invalid_request_error",
            ),
            (json!({"status": "PERMISSION_DENIED"}), "permission_error"),
            (json!({"status": "UNAUTHENTICATED"}), "authentication_error"),
            (json!({"status": "INTERNAL", "code": 500}), "api_error"),
            (json!({"code": 429}), "rate_limit_error"),
            (json!({"code": 401}), "authentication_error"),
            (json!({"code": 403}), "permission_error"),
            (json!({"code": 400}), "invalid_request_error"),
            (json!({"code": 422}), "invalid_request_error"),
            (json!({"code": 503}), "overloaded_error"),
            (json!({"code": 529}), "overloaded_error"),
            (json!({"code": "429"}), "rate_limit_error"),
            (json!({"code": 500}), "api_error"),
            (json!({"message": "boom"}), "api_error"),
        ];
        for (error, expected) in cases {
            assert_eq!(gemini_error_type(&error), expected, "error: {error}");
        }

        assert_eq!(gemini_error_message(&json!({"message": "boom"})), "boom");
        assert_eq!(
            gemini_error_message(&json!("plain failure")),
            "plain failure"
        );
        assert_eq!(
            gemini_error_message(&json!({"code": 500})),
            "{\"code\":500}"
        );
    }

    #[test]
    fn placeholder_error_object_is_not_fatal() {
        for placeholder in ["null", "{}", "false", "{\"message\":\"\"}", "{\"code\":0}"] {
            let output = collect_items_all_ok(
                ok_chunks(&[
                    &format!("data: {{\"error\":{placeholder},\"responseId\":\"resp_p\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{{\"content\":{{\"parts\":[{{\"text\":\"Hel\"}}]}}}}]}}\n\n"),
                    &format!("data: {{\"error\":{placeholder},\"responseId\":\"resp_p\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{{\"finishReason\":\"STOP\",\"content\":{{\"parts\":[{{\"text\":\"lo\"}}]}}}}]}}\n\n"),
                ]),
                None,
            );
            let events = parse_events(&output);
            let names = event_names(&events);

            assert!(!names.contains(&"error"), "{placeholder}: {names:?}");
            assert_eq!(names.last(), Some(&"message_stop"), "{placeholder}");
            assert!(output.contains("\"text\":\"Hel\""), "{placeholder}");
            assert!(output.contains("\"text\":\"lo\""), "{placeholder}");
            assert!(
                output.contains("\"stop_reason\":\"end_turn\""),
                "{placeholder}"
            );
        }
    }

    #[test]
    fn real_error_object_still_maps_to_rate_limit() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"error\":{\"code\":429,\"message\":\"x\",\"status\":\"RESOURCE_EXHAUSTED\"}}\n\n",
            ]),
            None,
        );
        let events = parse_events(&output);
        assert_eq!(event_names(&events), vec!["error"]);
        assert_eq!(events[0].1["error"]["type"], "rate_limit_error");
        assert_eq!(events[0].1["error"]["message"], "RESOURCE_EXHAUSTED: x");

        // A status alone, a code alone or a bare message is still fatal.
        for (error, expected) in [
            ("{\"status\":\"RESOURCE_EXHAUSTED\"}", "rate_limit_error"),
            ("{\"code\":429}", "rate_limit_error"),
            ("{\"message\":\"boom\"}", "api_error"),
            ("\"plain failure\"", "api_error"),
        ] {
            let output = collect_items_all_ok(
                ok_chunks(&[
                    TEXT_CHUNK_NO_FINISH,
                    &format!("data: {{\"error\":{error}}}\n\n"),
                ]),
                None,
            );
            let events = parse_events(&output);
            let names = event_names(&events);
            assert_eq!(names.last(), Some(&"error"), "{error}: {names:?}");
            assert_eq!(names.iter().filter(|name| **name == "error").count(), 1);
            assert_eq!(
                events.last().unwrap().1["error"]["type"],
                expected,
                "{error}"
            );
        }
    }

    #[test]
    fn text_stream_without_finish_reason_ends_as_max_tokens() {
        let output = collect_items_all_ok(ok_chunks(&[TEXT_CHUNK_NO_FINISH]), None);
        let events = parse_events(&output);
        let names = event_names(&events);

        assert_eq!(
            names,
            vec![
                "message_start",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop"
            ]
        );
        let (_, message_delta) = &events[4];
        assert_eq!(message_delta["delta"]["stop_reason"], "max_tokens");
        assert!(!output.contains("\"stop_reason\":\"end_turn\""));
        assert!(output.contains("Partial answer"));
    }

    #[test]
    fn truncated_text_stream_still_records_shadow_turn() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[TEXT_CHUNK_NO_FINISH]),
            Some((store.clone(), "provider-trunc", "session-trunc")),
        );

        assert!(output.contains("\"stop_reason\":\"max_tokens\""));
        let shadow = store
            .latest_assistant_content("provider-trunc", "session-trunc")
            .expect("the client keeps a max_tokens message, so the shadow turn must be recorded");
        assert_eq!(shadow["parts"][0]["text"], "Partial answer");
    }

    #[test]
    fn tool_call_stream_without_finish_reason_stays_tool_use() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_tool\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"id\":\"call_1\",\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":5,\"totalTokenCount\":8}}\n\n",
            ]),
            None,
        );
        let events = parse_events(&output);
        let names = event_names(&events);

        assert!(output.contains("\"type\":\"tool_use\""));
        assert!(!names.contains(&"error"));
        assert_eq!(names.last(), Some(&"message_stop"));
        assert!(output.contains("\"stop_reason\":\"tool_use\""));
    }

    #[test]
    fn empty_stream_emits_stream_truncated_error() {
        // No bytes at all.
        let output = collect_items_all_ok(Vec::new(), None);
        let events = parse_events(&output);
        assert_eq!(event_names(&events), vec!["error"]);
        assert_eq!(events[0].1["error"]["type"], "stream_truncated");

        // A metadata-only chunk sends `message_start` but produces no content
        // and no finishReason: still a truncation error, no success events.
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_empty\",\"modelVersion\":\"gemini-2.5-pro\",\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":4}}\n\n",
            ]),
            Some((store.clone(), "provider-empty", "session-empty")),
        );
        let events = parse_events(&output);
        let names = event_names(&events);
        assert_eq!(names.last(), Some(&"error"));
        assert_eq!(
            events.last().unwrap().1["error"]["type"],
            "stream_truncated"
        );
        assert!(!names.contains(&"message_delta"));
        assert!(!names.contains(&"message_stop"));
        assert!(store
            .latest_assistant_content("provider-empty", "session-empty")
            .is_none());
    }

    #[test]
    fn prompt_block_reason_still_emits_refusal() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_block\",\"modelVersion\":\"gemini-2.5-pro\",\"promptFeedback\":{\"blockReason\":\"SAFETY\"},\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":4}}\n\n",
            ]),
            None,
        );
        let events = parse_events(&output);
        let names = event_names(&events);

        assert!(!names.contains(&"error"));
        assert!(output.contains("Request blocked by Gemini safety filters: SAFETY"));
        assert!(output.contains("\"stop_reason\":\"refusal\""));
        assert_eq!(names.last(), Some(&"message_stop"));
    }

    #[test]
    fn streaming_malformed_function_call_emits_text_block_with_end_turn() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_mal\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"MALFORMED_FUNCTION_CALL\",\"finishMessage\":\"Malformed function call: Bash(\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":4}}\n\n",
            ]),
            Some((store.clone(), "provider-mal", "session-mal")),
        );
        let events = parse_events(&output);

        assert_eq!(
            event_names(&events),
            vec![
                "message_start",
                "content_block_start",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop"
            ]
        );
        assert_eq!(events[1].1["content_block"]["type"], "text");
        assert_eq!(
            events[2].1["delta"]["text"],
            "[Gemini stopped: MALFORMED_FUNCTION_CALL] Malformed function call: Bash("
        );
        assert_eq!(events[4].1["delta"]["stop_reason"], "end_turn");

        let shadow = store
            .latest_assistant_content("provider-mal", "session-mal")
            .expect("a notice turn must be recorded in the shadow store");
        assert_eq!(
            shadow["parts"],
            json!([{
                "text": "[Gemini stopped: MALFORMED_FUNCTION_CALL] Malformed function call: Bash("
            }])
        );
    }

    #[test]
    fn streaming_missing_thought_signature_emits_notice() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_sig\",\"modelVersion\":\"gemini-3-pro-preview\",\"candidates\":[{\"content\":{\"role\":\"model\"},\"finishReason\":\"MISSING_THOUGHT_SIGNATURE\"}]}\n\n",
            ]),
            None,
        );
        let events = parse_events(&output);
        let names = event_names(&events);

        assert!(!names.contains(&"error"));
        let text_deltas: Vec<&Value> = events
            .iter()
            .filter(|(name, _)| name == "content_block_delta")
            .map(|(_, data)| &data["delta"]["text"])
            .collect();
        assert_eq!(
            text_deltas,
            vec![&json!("[Gemini stopped: MISSING_THOUGHT_SIGNATURE]")]
        );
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
    }

    #[test]
    fn streaming_notice_not_emitted_with_visible_text() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_mal_text\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"MALFORMED_FUNCTION_CALL\",\"content\":{\"parts\":[{\"text\":\"Let me run it\"}]}}]}\n\n",
            ]),
            None,
        );

        assert!(output.contains("Let me run it"));
        assert!(!output.contains("[Gemini stopped:"));
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
    }

    #[test]
    fn transport_error_becomes_error_event() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let items: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::from(TEXT_CHUNK_NO_FINISH)),
            Err(std::io::Error::other("connection reset")),
            Ok(Bytes::from(
                "data: {\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Partial answer, more\"}]}}]}\n\n",
            )),
        ];
        let output =
            collect_items_all_ok(items, Some((store.clone(), "provider-io", "session-io")));
        let events = parse_events(&output);
        let names = event_names(&events);

        assert_eq!(names.last(), Some(&"error"));
        let (_, error) = events.last().unwrap();
        assert_eq!(error["error"]["type"], "stream_error");
        assert_eq!(error["error"]["message"], "Stream error: connection reset");
        assert!(!names.contains(&"message_delta"));
        assert!(!names.contains(&"message_stop"));
        assert!(
            !output.contains("more"),
            "input after the error must be ignored"
        );
        assert!(store
            .latest_assistant_content("provider-io", "session-io")
            .is_none());
    }

    // ------------------------------------------------------------------
    // A final SSE event without its trailing blank line is still parsed
    // before the EOF finishReason / truncation decision.
    // ------------------------------------------------------------------

    #[test]
    fn unterminated_final_tool_call_chunk_is_parsed() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_ut\",\"modelVersion\":\"m\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"Bash\",\"args\":{\"command\":\"ls\"}}}]},\"finishReason\":\"STOP\"}]}",
            ]),
            Some((store.clone(), "provider-ut", "session-ut")),
        );
        let events = parse_events(&output);
        let names = event_names(&events);

        assert!(
            !names.contains(&"error"),
            "complete stream reported as error: {names:?}"
        );
        assert!(output.contains("\"name\":\"Bash\""));
        assert!(output.contains("\"stop_reason\":\"tool_use\""));
        assert_eq!(names.last(), Some(&"message_stop"));
        assert!(store
            .latest_assistant_content("provider-ut", "session-ut")
            .is_some());
    }

    #[test]
    fn unterminated_final_text_chunk_is_parsed() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                TEXT_CHUNK_NO_FINISH,
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\" and the rest.\"}]},\"finishReason\":\"STOP\"}]}",
            ]),
            None,
        );

        assert!(output.contains("and the rest."), "tail text lost: {output}");
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
        assert!(!output.contains("\"stop_reason\":\"max_tokens\""));

        // CRLF framing and an unterminated tail split across two chunks.
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"responseId\":\"resp_crlf\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}]}\r\n\r\n",
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\" there\"}]},",
                "\"finishReason\":\"STOP\"}]}\r\n",
            ]),
            None,
        );
        assert!(output.contains("\"text\":\" there\""), "{output}");
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
    }

    #[test]
    fn unterminated_final_error_chunk_emits_single_error() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_items_all_ok(
            ok_chunks(&[
                TEXT_CHUNK_NO_FINISH,
                "data: {\"error\":{\"code\":503,\"message\":\"overloaded\",\"status\":\"UNAVAILABLE\"}}",
            ]),
            Some((store.clone(), "provider-ue", "session-ue")),
        );
        let events = parse_events(&output);
        let names = event_names(&events);

        assert_eq!(names.iter().filter(|name| **name == "error").count(), 1);
        assert_eq!(names.last(), Some(&"error"));
        assert_eq!(
            events.last().unwrap().1["error"]["type"],
            "overloaded_error"
        );
        assert!(store
            .latest_assistant_content("provider-ue", "session-ue")
            .is_none());
    }

    #[test]
    fn done_marker_ends_processing_before_unterminated_tail() {
        let output = collect_items_all_ok(
            ok_chunks(&[
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Done here\"}]},\"finishReason\":\"STOP\"}]}\n\n",
                "data: [DONE]\n\n",
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Done here, late\"}]}}]}",
            ]),
            None,
        );

        assert!(
            !output.contains("late"),
            "input after [DONE] must be ignored"
        );
        assert!(output.contains("\"stop_reason\":\"end_turn\""));
    }
}

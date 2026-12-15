//! Gemini Native streaming conversion module.
//!
//! Converts Gemini `streamGenerateContent?alt=sse` chunks into Anthropic-style
//! SSE events for Claude-compatible clients.

use super::anthropic_sse::AnthropicSseWriter;
use super::gemini_shadow::{GeminiShadowStore, GeminiToolCallMeta};
use super::streaming::StreamFailure;
use super::transform_gemini::{
    build_anthropic_usage, is_synthesized_tool_call_id, map_gemini_finish_reason,
    rectify_tool_call_parts, synthesize_tool_call_id, AnthropicToolSchemaHints,
};
use crate::proxy::sse::SseDecoder;
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;

/// Final outcome of a Gemini stream: the Anthropic stop_reason, or a failure
/// to report as an Anthropic `error` event instead of a successful end.
fn stream_outcome(
    reason: Option<&str>,
    has_tool_use: bool,
    blocked: bool,
) -> Result<&'static str, StreamFailure> {
    if blocked {
        return Ok("refusal");
    }
    if reason.is_none() {
        // A Gemini stream always ends with a finishReason; without one the
        // stream was cut (proxy idle timeout, server abort).
        return Err(StreamFailure::new(
            "api_error",
            "Gemini stream ended before a finishReason was received",
        ));
    }
    map_gemini_finish_reason(reason, has_tool_use)
        .map_err(|message| StreamFailure::new("api_error", message))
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

fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// `current` args equal `previous` args or extend them (every previous key kept
/// with the same value).
fn function_args_extend(previous: Option<&Value>, current: Option<&Value>) -> bool {
    let empty = json!({});
    let previous = previous.unwrap_or(&empty);
    let current = current.unwrap_or(&empty);
    if previous == current {
        return true;
    }
    match (previous.as_object(), current.as_object()) {
        (Some(previous), Some(current)) => previous
            .iter()
            .all(|(key, value)| current.get(key) == Some(value)),
        _ => false,
    }
}

/// Whether `current` is a (possibly grown) snapshot of the `previous` part.
fn part_extends(previous: &Value, current: &Value) -> bool {
    match (previous.get("functionCall"), current.get("functionCall")) {
        (Some(previous), Some(current)) => {
            let ids_compatible = match (non_empty_str(previous, "id"), non_empty_str(current, "id"))
            {
                (Some(previous), Some(current)) => previous == current,
                _ => true,
            };
            previous.get("name") == current.get("name")
                && ids_compatible
                && function_args_extend(previous.get("args"), current.get("args"))
        }
        (None, None) => match (
            previous.get("text").and_then(Value::as_str),
            current.get("text").and_then(Value::as_str),
        ) {
            (Some(previous_text), Some(current_text)) => {
                previous.get("thought") == current.get("thought")
                    && current_text.starts_with(previous_text)
            }
            (None, None) => previous == current,
            _ => false,
        },
        _ => false,
    }
}

/// Decide from structure whether `current` is a cumulative snapshot of `previous`
/// (Gemini relays that resend all parts so far) rather than an incremental chunk
/// (the Gemini API default: each chunk carries only new parts).
///
/// Every previous part must be extended in place. Text alone is ambiguous (an
/// incremental "**Note**" after "**" also starts with the previous text), so this
/// structural check only proves a stream cumulative once a chunk re-sends a
/// previous functionCall — incremental streams never repeat a complete call.
/// Text-only streams are told apart by [`TextSnapshots`].
fn chunk_is_cumulative(previous: &[Value], current: &[Value], cumulative_mode: bool) -> bool {
    if previous.is_empty() || current.len() < previous.len() {
        return false;
    }
    let extends = previous
        .iter()
        .zip(current)
        .all(|(previous, current)| part_extends(previous, current));
    extends && (cumulative_mode || resends_function_call(previous, current))
}

/// Whether `current` re-sends a functionCall of `previous` in a way an
/// incremental stream cannot: with the same non-empty id, or as part of a
/// snapshot that grew. An identical id-less call with nothing new may simply be
/// a second, identical call.
fn resends_function_call(previous: &[Value], current: &[Value]) -> bool {
    let grew = current.len() > previous.len()
        || previous
            .iter()
            .zip(current)
            .any(|(previous, current)| previous != current);
    previous.iter().zip(current).any(|(previous, current)| {
        let (Some(previous_call), Some(current_call)) =
            (previous.get("functionCall"), current.get("functionCall"))
        else {
            return false;
        };
        let same_id = matches!(
            (non_empty_str(previous_call, "id"), non_empty_str(current_call, "id")),
            (Some(previous), Some(current)) if previous == current
        );
        same_id || grew
    })
}

/// Shortest previous text whose extension counts towards proving a stream
/// cumulative: incremental streams also start with tiny repeated chunks ("\n"
/// then "\n\n", "1" then "1." then "1.5").
const MIN_SNAPSHOT_EVIDENCE_CHARS: usize = 3;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum TextStreamMode {
    #[default]
    Unknown,
    Cumulative,
    Incremental,
}

/// Turns the visible text of each Gemini chunk into the text to emit, for both
/// incremental streams (the Gemini API: each chunk carries new text) and
/// cumulative ones (relays that re-send all text so far) (CCS-206).
///
/// The first text chunk means the same either way. After it, a chunk whose text
/// starts with the previous chunk's text is ambiguous ("**" then "**Note**" is
/// incremental, "Hel" then "Hello" cumulative): it is held back instead of being
/// emitted. Two such chunks in a row, each extending a previous text of at
/// least [`MIN_SNAPSHOT_EVIDENCE_CHARS`] characters, with the text growing,
/// prove the stream cumulative, and only the new suffix is emitted. A chunk
/// that does not start with the previous text proves it incremental: held
/// chunks are emitted verbatim, then the chunk. Held chunks left at the end (or
/// when the stream fails) are emitted verbatim.
#[derive(Debug, Default)]
struct TextSnapshots {
    mode: TextStreamMode,
    /// Text the client has received.
    emitted: String,
    /// Visible text of the previous text chunk.
    previous: String,
    /// Ambiguous chunks not emitted yet, in order.
    held: Vec<String>,
    /// Consecutive chunks that started with the previous chunk's text.
    extensions: usize,
    /// One of those chunks was longer than the chunk before it.
    grew: bool,
}

impl TextSnapshots {
    /// Text to emit for a chunk's visible text. `known_cumulative`: the chunk
    /// structure already proved the stream cumulative (a re-sent functionCall).
    fn push(&mut self, text: &str, known_cumulative: bool) -> String {
        if text.is_empty() {
            return String::new();
        }
        if known_cumulative {
            self.mode = TextStreamMode::Cumulative;
        }
        let delta = match self.mode {
            TextStreamMode::Cumulative => self.snapshot_delta(text),
            TextStreamMode::Incremental => self.append(text.to_string()),
            TextStreamMode::Unknown if self.previous.is_empty() => self.append(text.to_string()),
            TextStreamMode::Unknown if text.starts_with(self.previous.as_str()) => {
                let evidence = self
                    .previous
                    .chars()
                    .nth(MIN_SNAPSHOT_EVIDENCE_CHARS - 1)
                    .is_some();
                if evidence {
                    self.extensions += 1;
                    self.grew |= text.len() > self.previous.len();
                }
                if self.extensions >= 2 && self.grew {
                    self.mode = TextStreamMode::Cumulative;
                    self.snapshot_delta(text)
                } else {
                    self.held.push(text.to_string());
                    String::new()
                }
            }
            TextStreamMode::Unknown => {
                self.mode = TextStreamMode::Incremental;
                let mut pending: String = self.held.drain(..).collect();
                pending.push_str(text);
                self.append(pending)
            }
        };
        self.previous = text.to_string();
        delta
    }

    /// End of the stream: chunks still held were never proven to be snapshots.
    fn finish(&mut self) -> String {
        let pending: String = self.held.drain(..).collect();
        self.append(pending)
    }

    fn is_cumulative(&self) -> bool {
        self.mode == TextStreamMode::Cumulative
    }

    /// The part of a full-text snapshot the client has not received. Held chunks
    /// are older snapshots of the same text. A snapshot that does not continue the
    /// emitted text (a relay glitch) is appended as-is.
    fn snapshot_delta(&mut self, text: &str) -> String {
        self.held.clear();
        match text.strip_prefix(self.emitted.as_str()) {
            Some(suffix) => {
                let delta = suffix.to_string();
                self.emitted = text.to_string();
                delta
            }
            None => self.append(text.to_string()),
        }
    }

    fn append(&mut self, text: String) -> String {
        self.emitted.push_str(&text);
        text
    }
}

/// Events that emit the text [`TextSnapshots`] still holds back, when the
/// stream ends or fails.
fn flush_held_text(
    text_snapshots: &mut TextSnapshots,
    text_block_index: &mut Option<u32>,
    writer: &mut AnthropicSseWriter,
) -> Vec<Bytes> {
    let held_text = text_snapshots.finish();
    if held_text.is_empty() {
        return Vec::new();
    }
    let index = *text_block_index.get_or_insert_with(|| writer.allocate_index());
    let mut events = Vec::with_capacity(2);
    if !writer.is_open(index) {
        events.push(writer.start_text(index));
    }
    events.push(writer.text_delta(index, &held_text));
    events
}

fn merge_tool_call_snapshots(
    tool_call_snapshots: &mut Vec<GeminiToolCallMeta>,
    incoming: Vec<GeminiToolCallMeta>,
    cumulative: bool,
) {
    // `cumulative` chunks re-send every part so far, so an incoming entry maps
    // back to the snapshot entry it describes:
    //
    // 1. If both sides carry a genuine Gemini id, match by id.
    // 2. Otherwise match by position in the cumulative `parts` array — this
    //    is how parallel no-id calls stay distinguishable.
    //
    // Incremental chunks only carry new parts: an id-less call there is always a
    // new call and is appended (only a genuine id can refer back to an earlier one).
    //
    // A previous implementation fell back to matching by `name`, which silently
    // merged two parallel calls to the same function into one entry (losing
    // the first call's args). That fallback is removed here.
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
                    if !cumulative {
                        return None;
                    }
                    // Fallback for the "synth -> real id upgrade" case:
                    // Gemini's cumulative stream may deliver the first chunk
                    // of a tool call without an id (we synthesize one) and
                    // then upgrade it to a genuine id on a later chunk. A
                    // pure id-match would miss the existing synthesized
                    // snapshot and push a second entry, yielding duplicate
                    // `tool_use` content blocks at stream end. If the
                    // same-position slot currently holds a synthesized id,
                    // merge into it — `or(preserved_id)` below will keep
                    // the real id, dropping the synthesized one.
                    tool_call_snapshots
                        .get(position)
                        .filter(|existing| {
                            matches!(
                                existing.id.as_deref(),
                                Some(id) if is_synthesized_tool_call_id(id)
                            )
                        })
                        .map(|_| position)
                }),
            None if !cumulative => None,
            None => tool_call_snapshots
                .get(position)
                .filter(|existing| match existing.id.as_deref() {
                    // Only merge into a positional match when the prior
                    // snapshot was itself id-less (or we synthesized one).
                    // A snapshot with a genuine Gemini id at this index is
                    // treated as a different call — the incoming entry gets
                    // its own synthesized id below.
                    Some(id) => is_synthesized_tool_call_id(id),
                    None => true,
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

pub fn create_anthropic_sse_stream_from_gemini<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    shadow_store: Option<Arc<GeminiShadowStore>>,
    provider_id: Option<String>,
    session_id: Option<String>,
    tool_schema_hints: Option<AnthropicToolSchemaHints>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    let converted = async_stream::stream! {
        let mut decoder = SseDecoder::new();
        let mut writer = AnthropicSseWriter::new();
        let mut message_id: Option<String> = None;
        let mut current_model: Option<String> = None;
        let mut text_snapshots = TextSnapshots::default();
        let mut text_block_index: Option<u32> = None;
        let mut tool_call_snapshots: Vec<GeminiToolCallMeta> = Vec::new();
        let mut text_thought_signature: Option<String> = None;
        let mut latest_usage: Option<Value> = None;
        let mut latest_finish_reason: Option<String> = None;
        let mut blocked_text: Option<String> = None;
        let mut previous_parts: Vec<Value> = Vec::new();
        let mut cumulative_mode = false;
        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    decoder.push(&bytes);

                    while let Some(event) = decoder.next_event() {
                        let Some(data) = event.data() else {
                            continue;
                        };
                        if data.trim() == "[DONE]" {
                            break;
                        }

                        let chunk_json: Value = match serde_json::from_str(&data) {
                            Ok(value) => value,
                            Err(_) => continue,
                        };

                        if let Some(failure) = StreamFailure::from_chunk(&chunk_json) {
                            log::warn!("[Claude/Gemini] upstream error in stream chunk: {}", failure.message());
                            for event in flush_held_text(&mut text_snapshots, &mut text_block_index, &mut writer) {
                                yield Ok(event);
                            }
                            yield Ok(failure.to_sse());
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

                        if !writer.has_started() {
                            yield Ok(writer.start(
                                &mut message_id,
                                &current_model.clone().unwrap_or_default(),
                                build_anthropic_usage(chunk_json.get("usageMetadata")),
                            ));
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
                                let cumulative = chunk_is_cumulative(
                                    &previous_parts,
                                    &rectified_parts,
                                    cumulative_mode,
                                );
                                cumulative_mode |= cumulative;
                                merge_tool_call_snapshots(
                                    &mut tool_call_snapshots,
                                    extract_tool_calls(&rectified_parts, tool_schema_hints.as_ref()),
                                    cumulative,
                                );
                                let visible_text = extract_visible_text(&rectified_parts);
                                if !rectified_parts.is_empty() {
                                    previous_parts = rectified_parts;
                                }
                                let delta = text_snapshots.push(&visible_text, cumulative);
                                // A text-only stream proven cumulative also re-sends
                                // its later parts (function calls included).
                                cumulative_mode |= text_snapshots.is_cumulative();
                                if !delta.is_empty() {
                                    let index = *text_block_index
                                        .get_or_insert_with(|| writer.allocate_index());
                                    if !writer.is_open(index) {
                                        yield Ok(writer.start_text(index));
                                    }
                                    yield Ok(writer.text_delta(index, &delta));
                                }
                            }
                        }
                    }
                }
                Err(error) => {
                    log::error!("[Claude/Gemini] stream error: {error}");
                    for event in flush_held_text(&mut text_snapshots, &mut text_block_index, &mut writer) {
                        yield Ok(event);
                    }
                    yield Ok(StreamFailure::new("api_error", format!("Stream error: {error}")).to_sse());
                    return;
                }
            }
        }

        for event in flush_held_text(&mut text_snapshots, &mut text_block_index, &mut writer) {
            yield Ok(event);
        }
        let accumulated_text = text_snapshots.emitted;

        let stop_reason = match stream_outcome(
            latest_finish_reason.as_deref(),
            !tool_call_snapshots.is_empty(),
            blocked_text.is_some(),
        ) {
            Ok(stop_reason) => stop_reason,
            Err(failure) => {
                log::warn!("[Claude/Gemini] {}", failure.message());
                yield Ok(failure.to_sse());
                return;
            }
        };

        if !writer.has_started() {
            yield Ok(writer.start(
                &mut message_id,
                &current_model.clone().unwrap_or_default(),
                build_anthropic_usage(latest_usage.as_ref()),
            ));
        }

        if accumulated_text.is_empty() {
            if let Some(blocked_text) = blocked_text.as_deref() {
                let index = *text_block_index.get_or_insert_with(|| writer.allocate_index());
                if !writer.is_open(index) {
                    yield Ok(writer.start_text(index));
                }
                yield Ok(writer.text_delta(index, blocked_text));
            }
        }

        if let Some(event) = text_block_index.and_then(|index| writer.close(index)) {
            yield Ok(event);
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
        //   1. Gemini `streamGenerateContent?alt=sse` chunks may be incremental
        //      or (some relays) cumulative snapshots of `content.parts`. Emitting a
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
            let index = writer.allocate_index();
            yield Ok(writer.start_tool(index, tool_call.id.as_deref().unwrap_or_default(), &tool_call.name));
            let args = serde_json::to_string(&tool_call.args).unwrap_or_else(|_| "{}".to_string());
            yield Ok(writer.input_json_delta(index, &args));
            if let Some(event) = writer.close(index) {
                yield Ok(event);
            }
        }

        let usage = build_anthropic_usage(latest_usage.as_ref());
        for event in writer.finish(Some(stop_reason), Some(usage)) {
            yield Ok(event);
        }
    };
    #[cfg(test)]
    let converted = super::anthropic_sse::check_anthropic_sse_stream(converted);
    converted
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

    #[test]
    fn converts_text_stream_to_anthropic_sse() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"resp_1\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":10,\"totalTokenCount\":13}}\n\n",
            "data: {\"responseId\":\"resp_1\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"lo\"}]}}],\"usageMetadata\":{\"promptTokenCount\":10,\"totalTokenCount\":15}}\n\n",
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
            "data: {\"responseId\":\"resp_3\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\" there\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\r\n\r\n",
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

    fn has_event(output: &str, event: &str) -> bool {
        output.contains(&format!("event: {event}\n"))
    }

    #[test]
    fn stream_without_finish_reason_emits_error_not_message_stop() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}]}\n\n",
            "data: {\"responseId\":\"r\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\" answer\"}]}}]}\n\n",
        ]);
        assert!(has_event(&output, "error"), "{output}");
        assert!(!has_event(&output, "message_stop"), "{output}");
        assert!(!has_event(&output, "message_delta"), "{output}");
    }

    #[test]
    fn in_band_error_chunk_emits_error_event_with_message() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}]}\n\n",
            "data: {\"error\":{\"code\":503,\"message\":\"overloaded\"}}\n\n",
        ]);
        assert!(has_event(&output, "error"), "{output}");
        assert!(output.contains("\"message\":\"overloaded\""), "{output}");
        assert!(output.contains("overloaded_error"), "{output}");
        assert!(!has_event(&output, "message_stop"), "{output}");
    }

    #[test]
    fn malformed_function_call_matches_non_streaming_outcome() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"r\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"MALFORMED_FUNCTION_CALL\",\"content\":{\"parts\":[]}}]}\n\n",
        ]);
        assert!(has_event(&output, "error"), "{output}");
        assert!(output.contains("MALFORMED_FUNCTION_CALL"), "{output}");
        assert!(!has_event(&output, "message_stop"), "{output}");
        assert!(!output.contains("end_turn"), "{output}");

        let non_stream = super::super::transform_gemini::gemini_to_anthropic(json!({
            "responseId": "r",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{ "finishReason": "MALFORMED_FUNCTION_CALL", "content": { "parts": [] } }]
        }));
        let error = non_stream.expect_err("non-streaming must also fail");
        assert!(error.to_string().contains("MALFORMED_FUNCTION_CALL"));
    }

    #[test]
    fn transport_error_emits_error_event() {
        let stream = futures::stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from(
                "data: {\"responseId\":\"r\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"partial\"}]}}]}\n\n",
            )),
            Err(std::io::Error::other("connection reset")),
        ]);
        let converted = create_anthropic_sse_stream_from_gemini(stream, None, None, None, None);
        let items = futures::executor::block_on(converted.collect::<Vec<_>>());
        let output = items
            .into_iter()
            .map(|item| String::from_utf8(item.expect("no raw Err").to_vec()).unwrap())
            .collect::<String>();
        assert!(has_event(&output, "error"), "{output}");
        assert!(output.contains("connection reset"), "{output}");
        assert!(!has_event(&output, "message_stop"), "{output}");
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

    /// CCS-117: the Gemini API streams incrementally, so two id-less calls in
    /// consecutive chunks are two calls, not a snapshot update of one.
    #[test]
    fn incremental_id_less_calls_in_separate_chunks_are_both_kept() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"rinc\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Tokyo\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":6}}\n\n",
                "data: {\"responseId\":\"rinc\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Osaka\"}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
            ],
            store.clone(),
            "provider-inc",
            "session-inc",
        );

        assert_eq!(
            output.matches("\"type\":\"tool_use\"").count(),
            2,
            "{output}"
        );
        assert!(output.contains("Tokyo") && output.contains("Osaka"));
        let shadow = store
            .latest_assistant_content("provider-inc", "session-inc")
            .expect("shadow turn recorded");
        let calls: Vec<&Value> = shadow["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|part| part.get("functionCall"))
            .collect();
        assert_eq!(calls.len(), 2, "{shadow}");
        assert_eq!(calls[0]["args"]["city"], "Tokyo");
        assert_eq!(calls[1]["args"]["city"], "Osaka");
        assert_ne!(calls[0]["id"], calls[1]["id"]);
    }

    /// CCS-117 follow-up: an identical id-less call in the next chunk is a
    /// second call (e.g. the same lookup twice), not a cumulative re-send.
    #[test]
    fn identical_id_less_calls_in_separate_chunks_are_both_kept() {
        let chunk = |finish: &str| {
            format!(
                "data: {{\"responseId\":\"rdup\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{{{finish}\"content\":{{\"parts\":[{{\"functionCall\":{{\"name\":\"get_weather\",\"args\":{{\"city\":\"Tokyo\"}}}}}}]}}}}],\"usageMetadata\":{{\"promptTokenCount\":4,\"totalTokenCount\":6}}}}\n\n"
            )
        };
        let first = chunk("");
        let second = chunk("\"finishReason\":\"STOP\",");
        let output = collect_stream_output(vec![first.as_str(), second.as_str()]);
        assert_eq!(
            output.matches("\"type\":\"tool_use\"").count(),
            2,
            "{output}"
        );
    }

    /// CCS-117: incremental text that happens to start with everything emitted
    /// so far is still appended, not treated as a cumulative snapshot.
    #[test]
    fn incremental_text_repeating_the_prefix_is_appended() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let output = collect_stream_output_with_shadow(
            vec![
                "data: {\"responseId\":\"rtxt\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"**\"}]}}]}\n\n",
                "data: {\"responseId\":\"rtxt\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"**Note**\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
            ],
            store.clone(),
            "provider-txt",
            "session-txt",
        );

        assert!(output.contains("\"text\":\"**\""), "{output}");
        assert!(output.contains("\"text\":\"**Note**\""), "{output}");
        let shadow = store
            .latest_assistant_content("provider-txt", "session-txt")
            .unwrap();
        assert_eq!(shadow["parts"][0]["text"], "****Note**");
    }

    /// The `text_delta` texts of a converted stream, in order.
    fn text_deltas(output: &str) -> Vec<String> {
        output
            .split("\n\n")
            .filter_map(|frame| {
                let data = frame.lines().find_map(|line| line.strip_prefix("data: "))?;
                let event: Value = serde_json::from_str(data).ok()?;
                (event.pointer("/delta/type") == Some(&json!("text_delta"))).then(|| {
                    event["delta"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
            })
            .collect()
    }

    fn text_chunk(text: &str, finish: bool) -> String {
        let finish = if finish {
            "\"finishReason\":\"STOP\","
        } else {
            ""
        };
        format!(
            "data: {{\"responseId\":\"rtext\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{{{finish}\"content\":{{\"parts\":[{{\"text\":{}}}]}}}}]}}\n\n",
            json!(text)
        )
    }

    fn text_stream_deltas(texts: &[&str]) -> Vec<String> {
        let chunks: Vec<String> = texts
            .iter()
            .enumerate()
            .map(|(i, text)| text_chunk(text, i + 1 == texts.len()))
            .collect();
        let output = collect_stream_output(chunks.iter().map(String::as_str).collect());
        assert!(output.contains("event: message_stop"), "{output}");
        text_deltas(&output)
    }

    /// CCS-206: a text-only cumulative stream (no function calls) emits its
    /// text once instead of re-emitting every earlier snapshot.
    #[test]
    fn text_only_cumulative_stream_emits_text_once() {
        let store = Arc::new(GeminiShadowStore::with_limits(8, 4));
        let chunks = [
            text_chunk("Hel", false),
            text_chunk("Hello", false),
            text_chunk("Hello world", true),
        ];
        let output = collect_stream_output_with_shadow(
            chunks.iter().map(String::as_str).collect(),
            store.clone(),
            "provider-cum",
            "session-cum",
        );
        assert_eq!(text_deltas(&output).concat(), "Hello world", "{output}");
        let shadow = store
            .latest_assistant_content("provider-cum", "session-cum")
            .unwrap();
        assert_eq!(shadow["parts"][0]["text"], "Hello world");

        // A final chunk that repeats the full snapshot adds nothing.
        let deltas = text_stream_deltas(&["Hel", "Hello", "Hello world", "Hello world"]);
        assert_eq!(deltas.concat(), "Hello world", "{deltas:?}");
    }

    /// CCS-206: chunks held back as possible snapshots are emitted verbatim once
    /// a later chunk shows the stream is incremental, or at the end.
    #[test]
    fn held_text_chunks_are_emitted_verbatim_for_incremental_streams() {
        assert_eq!(
            text_stream_deltas(&["**", "**Note**", " follows."]),
            vec!["**", "**Note** follows."]
        );
        // Repeated identical chunks never grew: not proven cumulative.
        assert_eq!(text_stream_deltas(&["-", "-", "-"]).concat(), "---");
        // Once incremental, a later chunk that repeats the text is kept.
        assert_eq!(
            text_stream_deltas(&["Hi", " there", " there", " there friend"]).concat(),
            "Hi there there there friend"
        );
    }

    /// CCS-206 follow-up: tiny repeated chunks at the start of an incremental
    /// stream do not prove it cumulative, so nothing is dropped and later
    /// identical id-less calls stay separate.
    #[test]
    fn short_repeated_chunks_do_not_prove_a_stream_cumulative() {
        assert_eq!(
            text_stream_deltas(&["\n", "\n", "\n\n"]).concat(),
            "\n\n\n\n"
        );
        assert_eq!(
            text_stream_deltas(&["==", "==", "===="]).concat(),
            "========"
        );
        assert_eq!(text_stream_deltas(&["1", "1.", "1.5"]).concat(), "11.1.5");
        // Three characters of evidence still prove a cumulative stream.
        assert_eq!(
            text_stream_deltas(&["Hel", "Hello", "Hello world"]).concat(),
            "Hello world"
        );
        assert_eq!(
            text_stream_deltas(&["H", "He", "Hel", "Hello", "Hello world"]).concat(),
            "Hello world"
        );

        let call = "{\"functionCall\":{\"name\":\"f\",\"args\":{}}}";
        let mut chunks: Vec<String> = ["\n", "\n", "\n\n"]
            .iter()
            .map(|text| text_chunk(text, false))
            .collect();
        chunks.push(format!(
            "data: {{\"responseId\":\"rtext\",\"candidates\":[{{\"content\":{{\"parts\":[{call}]}}}}]}}\n\n"
        ));
        chunks.push(format!(
            "data: {{\"responseId\":\"rtext\",\"candidates\":[{{\"finishReason\":\"STOP\",\"content\":{{\"parts\":[{call}]}}}}]}}\n\n"
        ));
        let output = collect_stream_output(chunks.iter().map(String::as_str).collect());
        assert_eq!(text_deltas(&output).concat(), "\n\n\n\n", "{output}");
        assert_eq!(
            output.matches("\"type\":\"tool_use\"").count(),
            2,
            "{output}"
        );
    }

    /// CCS-206 follow-up: text held back as a possible snapshot reaches the
    /// client before an upstream error ends the stream.
    #[test]
    fn held_text_is_emitted_before_a_stream_failure() {
        let error_chunk = "data: {\"error\":{\"code\":500,\"message\":\"backend failed\",\"status\":\"INTERNAL\"}}\n\n";
        let chunks = [text_chunk("**", false), text_chunk("**Note**", false)];
        let mut with_error: Vec<&str> = chunks.iter().map(String::as_str).collect();
        with_error.push(error_chunk);
        let output = collect_stream_output(with_error);
        assert_eq!(text_deltas(&output), vec!["**", "**Note**"], "{output}");
        assert!(
            output.find("**Note**").unwrap() < output.find("event: error").unwrap(),
            "{output}"
        );

        let items: Vec<Result<Bytes, std::io::Error>> = chunks
            .iter()
            .map(|chunk| Ok(Bytes::from(chunk.clone())))
            .chain([Err(std::io::Error::other("connection reset"))])
            .collect();
        let converted = create_anthropic_sse_stream_from_gemini(
            futures::stream::iter(items),
            None,
            None,
            None,
            None,
        );
        let output = futures::executor::block_on(converted.collect::<Vec<_>>())
            .into_iter()
            .map(|item| String::from_utf8(item.unwrap().to_vec()).unwrap())
            .collect::<String>();
        assert_eq!(text_deltas(&output), vec!["**", "**Note**"], "{output}");
        assert!(output.contains("connection reset"), "{output}");
    }

    /// Once a chunk re-sends a previous functionCall the stream is known to be
    /// cumulative, and text snapshots are de-duplicated by prefix.
    #[test]
    fn cumulative_stream_text_snapshots_are_deduplicated() {
        let output = collect_stream_output(vec![
            "data: {\"responseId\":\"rcum\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"},{\"functionCall\":{\"name\":\"f\",\"args\":{}}}]}}]}\n\n",
            "data: {\"responseId\":\"rcum\",\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hello\"},{\"functionCall\":{\"name\":\"f\",\"args\":{}}}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
        ]);

        assert!(output.contains("\"text\":\"Hel\""), "{output}");
        assert!(output.contains("\"text\":\"lo\""), "{output}");
        assert_eq!(
            output.matches("\"type\":\"tool_use\"").count(),
            1,
            "{output}"
        );
    }

    #[test]
    fn missing_response_id_synthesizes_message_id() {
        let output = collect_stream_output(vec![
            "data: {\"modelVersion\":\"gemini-2.5-pro\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hi\"}]}}]}\n\n",
            "data: {\"responseId\":\"\",\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"Hi there\"}]}}],\"usageMetadata\":{\"promptTokenCount\":4,\"totalTokenCount\":9}}\n\n",
        ]);

        assert!(output.contains("\"id\":\"msg_"), "{output}");
        assert!(!output.contains("\"id\":\"\""), "{output}");
    }
}

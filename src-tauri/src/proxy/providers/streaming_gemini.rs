//! Gemini Native streaming conversion module.
//!
//! Converts Gemini `streamGenerateContent?alt=sse` chunks into Anthropic-style
//! SSE events for Claude-compatible clients.

use super::bridge::anthropic::encode_stream_event;
use super::bridge::ir::{StreamBlock, StreamEvent};
use super::bridge_common::StopReason;
use super::gemini_shadow::{GeminiShadowStore, GeminiToolCallMeta};
use super::transform_gemini::{
    build_anthropic_usage, is_synthesized_tool_call_id, rectify_tool_call_parts,
    synthesize_tool_call_id, AnthropicToolSchemaHints,
};
use crate::proxy::sse::{Codec, SseFrame};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// Gemini finish reason for the streamed message: a blocked prompt is a
/// refusal; unknown reasons fall back to the tool-use / end-turn default.
fn map_finish_reason(reason: Option<&str>, has_tool_use: bool, blocked: bool) -> StopReason {
    if blocked {
        return StopReason::Refusal;
    }
    StopReason::from_gemini_finish_reason(reason, has_tool_use).unwrap_or(if has_tool_use {
        StopReason::ToolUse
    } else {
        StopReason::EndTurn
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

fn merge_tool_call_snapshots(
    tool_call_snapshots: &mut Vec<GeminiToolCallMeta>,
    incoming: Vec<GeminiToolCallMeta>,
) {
    // Gemini's `streamGenerateContent?alt=sse` delivers each chunk as the
    // cumulative snapshot of `content.parts`. For the same tool call across
    // chunks we therefore need to map an incoming entry back to whichever
    // snapshot entry it describes:
    //
    // 1. If both sides carry a genuine Gemini id, match by id.
    // 2. Otherwise match by position in the cumulative `parts` array — this
    //    is how parallel no-id calls stay distinguishable.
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

/// Decoder state for one Gemini SSE stream (REF-03 / REF-04): each Gemini
/// chunk and the end of the stream become bridge IR [`StreamEvent`]s, which
/// the generator encodes as Anthropic SSE.
#[derive(Default)]
struct GeminiToAnthropicStream {
    tool_schema_hints: Option<AnthropicToolSchemaHints>,
    message_id: Option<String>,
    current_model: Option<String>,
    has_sent_message_start: bool,
    accumulated_text: String,
    text_block_index: Option<u32>,
    next_content_index: u32,
    open_indices: HashSet<u32>,
    tool_call_snapshots: Vec<GeminiToolCallMeta>,
    text_thought_signature: Option<String>,
    latest_usage: Option<Value>,
    latest_finish_reason: Option<String>,
    blocked_text: Option<String>,
}

impl GeminiToAnthropicStream {
    fn message_start(&self, usage: Option<&Value>) -> StreamEvent {
        StreamEvent::MessageStart {
            id: self.message_id.clone().unwrap_or_default(),
            model: self.current_model.clone().unwrap_or_default(),
            usage: build_anthropic_usage(usage),
        }
    }

    /// Append `text` to the (single) text block, opening it on first use.
    fn push_text_delta(&mut self, text: &str, out: &mut Vec<StreamEvent>) {
        let next_content_index = &mut self.next_content_index;
        let index = *self.text_block_index.get_or_insert_with(|| {
            let assigned = *next_content_index;
            *next_content_index += 1;
            assigned
        });

        if !self.open_indices.contains(&index) {
            out.push(StreamEvent::BlockStart {
                index,
                block: StreamBlock::Text,
            });
            self.open_indices.insert(index);
        }

        out.push(StreamEvent::TextDelta {
            index,
            text: text.to_string(),
        });
    }

    /// Handle one parsed `GenerateContentResponse` chunk.
    fn on_chunk(&mut self, chunk_json: &Value, out: &mut Vec<StreamEvent>) {
        if self.message_id.is_none() {
            self.message_id = chunk_json
                .get("responseId")
                .and_then(|value| value.as_str())
                .map(ToString::to_string);
        }
        if self.current_model.is_none() {
            self.current_model = chunk_json
                .get("modelVersion")
                .and_then(|value| value.as_str())
                .map(ToString::to_string);
        }
        if self.latest_usage.is_none() {
            self.latest_usage = chunk_json.get("usageMetadata").cloned();
        }

        if !self.has_sent_message_start {
            out.push(self.message_start(chunk_json.get("usageMetadata")));
            self.has_sent_message_start = true;
        }

        if let Some(reason) = chunk_json
            .get("promptFeedback")
            .and_then(|value| value.get("blockReason"))
            .and_then(|value| value.as_str())
        {
            self.blocked_text = Some(format!(
                "Request blocked by Gemini safety filters: {reason}"
            ));
        }

        let Some(candidate) = chunk_json
            .get("candidates")
            .and_then(|value| value.as_array())
            .and_then(|value| value.first())
        else {
            return;
        };
        if let Some(reason) = candidate
            .get("finishReason")
            .and_then(|value| value.as_str())
        {
            self.latest_finish_reason = Some(reason.to_string());
        }
        if let Some(usage) = chunk_json.get("usageMetadata") {
            self.latest_usage = Some(usage.clone());
        }
        if let Some(parts) = candidate
            .get("content")
            .and_then(|value| value.get("parts"))
            .and_then(|value| value.as_array())
        {
            self.on_parts(parts, out);
        }
    }

    fn on_parts(&mut self, parts: &[Value], out: &mut Vec<StreamEvent>) {
        let mut rectified_parts = parts.to_vec();
        rectify_tool_call_parts(&mut rectified_parts, self.tool_schema_hints.as_ref());
        if let Some(signature) = extract_text_thought_signature(parts) {
            self.text_thought_signature = Some(signature);
        }
        merge_tool_call_snapshots(
            &mut self.tool_call_snapshots,
            extract_tool_calls(&rectified_parts, self.tool_schema_hints.as_ref()),
        );
        let visible_text = extract_visible_text(&rectified_parts);
        if visible_text.is_empty() {
            return;
        }
        // Gemini sends cumulative snapshots; some gateways send deltas.
        let is_cumulative = visible_text.starts_with(&self.accumulated_text);
        let delta = if is_cumulative {
            visible_text[self.accumulated_text.len()..].to_string()
        } else {
            visible_text.clone()
        };
        if delta.is_empty() {
            return;
        }
        self.push_text_delta(&delta, out);
        if is_cumulative {
            self.accumulated_text = visible_text;
        } else {
            self.accumulated_text.push_str(&delta);
        }
    }

    /// End of the upstream stream: close the text block, record the shadow
    /// turn, emit tool calls and the closing message events.
    fn finish(
        mut self,
        shadow: Option<(&GeminiShadowStore, &str, &str)>,
        out: &mut Vec<StreamEvent>,
    ) {
        if !self.has_sent_message_start {
            out.push(self.message_start(self.latest_usage.as_ref()));
        }

        if self.accumulated_text.is_empty() {
            if let Some(blocked_text) = self.blocked_text.clone() {
                self.push_text_delta(&blocked_text, out);
            }
        }

        if let Some(index) = self.text_block_index {
            if self.open_indices.remove(&index) {
                out.push(StreamEvent::BlockStop { index });
            }
        }

        if let Some((store, provider_id, session_id)) = shadow {
            let tool_calls = self.tool_call_snapshots.clone();
            let shadow_text = if self.accumulated_text.is_empty() {
                self.blocked_text.as_deref()
            } else {
                Some(self.accumulated_text.as_str())
            };
            let shadow_parts = build_shadow_assistant_parts(
                shadow_text,
                self.text_thought_signature.as_deref(),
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
        for tool_call in &self.tool_call_snapshots {
            let index = self.next_content_index;
            self.next_content_index += 1;

            out.push(StreamEvent::BlockStart {
                index,
                block: StreamBlock::ToolUse {
                    id: tool_call.id.clone().unwrap_or_default(),
                    name: tool_call.name.clone(),
                    empty_input: false,
                    call: Default::default(),
                },
            });

            out.push(StreamEvent::InputJsonDelta {
                index,
                partial_json: serde_json::to_string(&tool_call.args)
                    .unwrap_or_else(|_| "{}".to_string()),
            });

            out.push(StreamEvent::BlockStop { index });
        }

        let stop_reason = map_finish_reason(
            self.latest_finish_reason.as_deref(),
            !self.tool_call_snapshots.is_empty(),
            self.blocked_text.is_some(),
        );
        out.push(StreamEvent::MessageDelta {
            stop_reason: Some(stop_reason),
            usage: build_anthropic_usage(self.latest_usage.as_ref()),
        });
        out.push(StreamEvent::MessageStop);
    }
}

pub fn create_anthropic_sse_stream_from_gemini<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    shadow_store: Option<Arc<GeminiShadowStore>>,
    provider_id: Option<String>,
    session_id: Option<String>,
    tool_schema_hints: Option<AnthropicToolSchemaHints>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut codec = Codec::default();
        let mut state = GeminiToAnthropicStream {
            tool_schema_hints,
            ..Default::default()
        };
        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    codec.push(&bytes);

                    while let Some(block) = codec.next_block() {
                        if block.trim().is_empty() {
                            continue;
                        }

                        let Some(data) = SseFrame::parse(&block).data() else {
                            continue;
                        };
                        if data.trim() == "[DONE]" {
                            break;
                        }

                        let chunk_json: Value = match serde_json::from_str(&data) {
                            Ok(value) => value,
                            Err(_) => continue,
                        };

                        let mut out = Vec::new();
                        state.on_chunk(&chunk_json, &mut out);
                        for event in &out {
                            yield Ok(encode_stream_event(event));
                        }
                    }
                }
                Err(error) => {
                    yield Err(std::io::Error::other(error.to_string()));
                    return;
                }
            }
        }

        let mut out = Vec::new();
        let shadow = match (shadow_store.as_deref(), provider_id.as_deref(), session_id.as_deref()) {
            (Some(store), Some(provider_id), Some(session_id)) => Some((store, provider_id, session_id)),
            _ => None,
        };
        state.finish(shadow, &mut out);
        for event in &out {
            yield Ok(encode_stream_event(event));
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // tests drive streams with block_on
mod tests;

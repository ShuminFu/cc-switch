//! OpenAI Responses SSE encoder for the stream IR (REF-04).
//!
//! Turns [`StreamEvent`]s into the Responses event stream the Codex client
//! understands (`response.created` … `response.completed`), whatever the
//! upstream protocol (OpenAI Chat SSE, Anthropic SSE). The event envelopes
//! themselves come from `codex_responses_sse`.

use super::ir::{OutputItemIds, StopReason, StreamBlock, StreamEvent};
use super::openai_responses::{message_item_id, reasoning_item_id, response_id};
use crate::proxy::json_canonical::canonicalize_tool_arguments_str;
use crate::proxy::providers::codex_responses_sse as sse;
use crate::proxy::providers::transform_codex_anthropic::responses_reasoning_item_from_anthropic_block;
use crate::proxy::providers::transform_codex_chat::{
    custom_tool_input_from_chat_arguments, response_tool_call_item_from_chat_name,
    response_tool_call_item_id_from_chat_name, CodexToolContext,
};
use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Wire details that differ between the established Codex streams.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StreamOptions {
    /// Message / reasoning item ids (see [`OutputItemIds`]).
    pub item_ids: OutputItemIds,
    /// Stream a custom tool's input as one `custom_tool_call_input.delta`
    /// before its `.done` event (the Chat bridge does; Anthropic does not).
    pub custom_input_delta: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Reasoning,
    Tool,
}

#[derive(Debug)]
struct BlockState {
    kind: BlockKind,
    output_index: u32,
    item_id: String,
    /// Everything streamed into the block (plus its prefill).
    text: String,
    /// Reasoning: the source block carried opaquely, `signature` applied.
    source: Option<Value>,
    signature: Option<String>,
    visible_summary: bool,
    call_id: String,
    name: String,
    reasoning: Option<String>,
    arguments: Option<String>,
    incomplete: bool,
    done: bool,
}

/// Stateful Responses SSE encoder: one per response stream.
pub(crate) struct StreamEncoder {
    options: StreamOptions,
    tool_context: CodexToolContext,
    started: bool,
    response_id: String,
    model: String,
    created_at: u64,
    usage: Option<Value>,
    stop_reason: Option<StopReason>,
    next_output_index: u32,
    blocks: BTreeMap<u32, BlockState>,
    output_items: Vec<(u32, Value)>,
}

impl StreamEncoder {
    pub(crate) fn new(options: StreamOptions, tool_context: CodexToolContext) -> Self {
        Self {
            options,
            tool_context,
            started: false,
            response_id: response_id(None),
            model: String::new(),
            created_at: 0,
            usage: None,
            stop_reason: None,
            next_output_index: 0,
            blocks: BTreeMap::new(),
            output_items: Vec::new(),
        }
    }

    pub(crate) fn tool_context(&self) -> &CodexToolContext {
        &self.tool_context
    }

    /// Encode one event (zero or more Responses SSE events).
    pub(crate) fn encode(&mut self, event: &StreamEvent) -> Vec<Bytes> {
        match event {
            StreamEvent::MessageStart { id, model, usage } => {
                if !id.is_empty() {
                    self.response_id = response_id(Some(id));
                }
                if !model.is_empty() {
                    self.model = model.clone();
                }
                if !usage.is_null() {
                    self.usage = Some(usage.clone());
                }
                self.start()
            }
            StreamEvent::MessageUpdate {
                id,
                model,
                created_at,
                usage,
            } => {
                if let Some(id) = id {
                    self.response_id = response_id(Some(id));
                }
                if let Some(model) = model {
                    self.model = model.clone();
                }
                if let Some(created_at) = created_at {
                    self.created_at = *created_at;
                }
                if let Some(usage) = usage {
                    self.usage = Some(usage.clone());
                }
                Vec::new()
            }
            StreamEvent::BlockStart { index, block } => self.block_start(*index, block),
            StreamEvent::BlockPrefill { index, text } => {
                if let Some(block) = self.blocks.get_mut(index) {
                    block.text = text.clone();
                }
                Vec::new()
            }
            StreamEvent::TextDelta { index, text } => self
                .delta(*index, text, |block| {
                    sse::output_text_delta(block.output_index, &block.item_id, text)
                })
                .into_iter()
                .collect(),
            StreamEvent::ThinkingDelta { index, thinking } => {
                let events = self.delta(*index, thinking, |block| {
                    sse::reasoning_summary_text_delta(block.output_index, &block.item_id, thinking)
                });
                if let Some(block) = self.blocks.get_mut(index) {
                    if let Some(source) = block.source.as_mut() {
                        source["thinking"] = json!(block.text);
                    }
                }
                events.into_iter().collect()
            }
            StreamEvent::InputJsonDelta {
                index,
                partial_json,
            } => {
                let custom = self
                    .blocks
                    .get(index)
                    .is_some_and(|block| self.tool_context.is_custom_tool_chat_name(&block.name));
                let events = self.delta(*index, partial_json, |block| {
                    sse::function_call_arguments_delta(
                        block.output_index,
                        &block.item_id,
                        partial_json,
                    )
                });
                // A custom tool's input is only sent whole, on completion.
                if custom {
                    Vec::new()
                } else {
                    events.into_iter().collect()
                }
            }
            StreamEvent::SignatureDelta { index, signature } => {
                if let Some(block) = self.blocks.get_mut(index) {
                    block.signature = Some(signature.clone());
                    if let Some(source) = block.source.as_mut() {
                        source["signature"] = json!(signature);
                    }
                }
                Vec::new()
            }
            StreamEvent::ToolCallDone {
                index,
                arguments,
                reasoning,
                incomplete,
            } => {
                if let Some(block) = self.blocks.get_mut(index) {
                    block.arguments = Some(arguments.clone());
                    block.reasoning = reasoning.clone();
                    block.incomplete = *incomplete;
                }
                Vec::new()
            }
            StreamEvent::BlockStop { index } => self.block_stop(*index),
            StreamEvent::MessageDelta { stop_reason, usage } => {
                if stop_reason.is_some() {
                    self.stop_reason = *stop_reason;
                }
                if !usage.is_null() {
                    self.usage = Some(usage.clone());
                }
                Vec::new()
            }
            StreamEvent::MessageStop => {
                let mut events = self.start();
                let stop_reason = self.stop_reason;
                // pause_turn is unreachable for Codex (its requests declare no
                // Anthropic server-side tools); if it occurs, warn and complete.
                if stop_reason == Some(StopReason::PauseTurn) {
                    log::warn!("[Codex] Received unexpected Anthropic stop_reason=pause_turn, treating it as completed");
                }
                let (status, incomplete_reason) = stop_reason
                    .map(StopReason::responses_status)
                    .unwrap_or(("completed", None));
                let mut response = self.base_response(status, self.completed_output_items());
                if let Some(reason) = incomplete_reason {
                    response["incomplete_details"] = json!({ "reason": reason });
                }
                events.push(sse::response_completed(&response));
                events
            }
            StreamEvent::Error {
                error_type,
                message,
            } => {
                let mut error = json!({ "message": message });
                if !error_type.is_empty() {
                    error["type"] = json!(error_type);
                }
                let mut response = self.base_response("failed", self.completed_output_items());
                response["error"] = error;
                vec![sse::response_failed(&response)]
            }
        }
    }

    fn start(&mut self) -> Vec<Bytes> {
        if self.started {
            return Vec::new();
        }
        self.started = true;
        let response = self.base_response("in_progress", Vec::new());
        vec![
            sse::response_created(&response),
            sse::response_in_progress(&response),
        ]
    }

    fn base_response(&self, status: &str, output: Vec<Value>) -> Value {
        json!({
            "id": self.response_id,
            "object": "response",
            "created_at": self.created_at,
            "status": status,
            "model": self.model,
            "output": output,
            "usage": self.usage.clone().unwrap_or_else(|| {
                crate::proxy::providers::bridge_common::TokenCounts::default().to_responses_json(0)
            })
        })
    }

    fn completed_output_items(&self) -> Vec<Value> {
        let mut items = self.output_items.clone();
        items.sort_by_key(|(output_index, _)| *output_index);
        items.into_iter().map(|(_, item)| item).collect()
    }

    /// Append to a block's text and build its delta event (deltas reach a
    /// block even after it closed, as the upstream sent them).
    fn delta(
        &mut self,
        index: u32,
        text: &str,
        event: impl FnOnce(&BlockState) -> Bytes,
    ) -> Option<Bytes> {
        let block = self.blocks.get_mut(&index)?;
        block.text.push_str(text);
        Some(event(block))
    }

    fn block_start(&mut self, index: u32, block: &StreamBlock) -> Vec<Bytes> {
        let mut events = self.start();
        let output_index = self.next_output_index;
        self.next_output_index += 1;
        let ids = self.options.item_ids;
        let index_usize = output_index as usize;
        let state = |kind, item_id: String| BlockState {
            kind,
            output_index,
            item_id,
            text: String::new(),
            source: None,
            signature: None,
            visible_summary: false,
            call_id: String::new(),
            name: String::new(),
            reasoning: None,
            arguments: None,
            incomplete: false,
            done: false,
        };

        let state = match block {
            StreamBlock::Text => {
                let item_id = message_item_id(ids, &self.response_id, index_usize);
                events.push(sse::message_item_added(output_index, &item_id));
                events.push(sse::message_content_part_added(output_index, &item_id));
                state(BlockKind::Text, item_id)
            }
            StreamBlock::Thinking { source } | StreamBlock::RedactedThinking { source, .. } => {
                let item_id = reasoning_item_id(ids, &self.response_id, index_usize);
                events.push(sse::reasoning_item_added(output_index, &item_id));
                let visible_summary = matches!(block, StreamBlock::Thinking { .. });
                if visible_summary {
                    events.push(sse::reasoning_summary_part_added(output_index, &item_id));
                }
                BlockState {
                    source: source.clone(),
                    visible_summary,
                    ..state(BlockKind::Reasoning, item_id)
                }
            }
            StreamBlock::ToolUse { id, name, call, .. } => {
                let item_id =
                    response_tool_call_item_id_from_chat_name(id, name, &self.tool_context);
                let item = response_tool_call_item_from_chat_name(
                    &item_id,
                    "in_progress",
                    id,
                    name,
                    "",
                    call.reasoning.as_deref(),
                    &self.tool_context,
                );
                events.push(sse::output_item_added(output_index, &item));
                BlockState {
                    call_id: id.clone(),
                    name: name.clone(),
                    reasoning: call.reasoning.clone(),
                    ..state(BlockKind::Tool, item_id)
                }
            }
        };
        self.blocks.insert(index, state);
        events
    }

    fn block_stop(&mut self, index: u32) -> Vec<Bytes> {
        let Some(block) = self.blocks.get_mut(&index) else {
            return Vec::new();
        };
        if block.done {
            return Vec::new();
        }
        block.done = true;
        let output_index = block.output_index;
        let item_id = block.item_id.clone();
        let text = block.text.clone();

        match block.kind {
            BlockKind::Text => {
                let (events, item) = sse::message_close(output_index, &item_id, &text);
                self.output_items.push((output_index, item));
                events
            }
            BlockKind::Reasoning => match block.source.clone() {
                // Anthropic thinking travels as `encrypted_content`; without a
                // signature there is nothing replayable and no item.
                Some(mut source) => {
                    if source.get("type").and_then(Value::as_str) == Some("thinking") {
                        source["thinking"] = json!(text);
                    }
                    let Some(item) =
                        responses_reasoning_item_from_anthropic_block(&item_id, &source)
                    else {
                        return Vec::new();
                    };
                    let events = sse::reasoning_close_with_item(
                        output_index,
                        &item_id,
                        &text,
                        &item,
                        block.visible_summary,
                    );
                    self.output_items.push((output_index, item));
                    events
                }
                None => {
                    let (events, item) = sse::reasoning_close(output_index, &item_id, &text);
                    self.output_items.push((output_index, item));
                    events
                }
            },
            BlockKind::Tool => {
                let arguments = block
                    .arguments
                    .clone()
                    .unwrap_or_else(|| canonicalize_tool_arguments_str(&text));
                let incomplete = block.incomplete;
                let item = response_tool_call_item_from_chat_name(
                    &item_id,
                    if incomplete {
                        "incomplete"
                    } else {
                        "completed"
                    },
                    &block.call_id,
                    &block.name,
                    &arguments,
                    block.reasoning.as_deref(),
                    &self.tool_context,
                );
                let mut events = Vec::new();
                if !incomplete {
                    if self.tool_context.is_custom_tool_chat_name(&block.name) {
                        let input = custom_tool_input_from_chat_arguments(&arguments);
                        if self.options.custom_input_delta && !input.is_empty() {
                            events.push(sse::custom_tool_call_input_delta(
                                output_index,
                                &item_id,
                                &input,
                            ));
                        }
                        events.push(sse::custom_tool_call_input_done(
                            output_index,
                            &item_id,
                            &input,
                        ));
                    } else {
                        events.push(sse::function_call_arguments_done(
                            output_index,
                            &item_id,
                            &arguments,
                        ));
                    }
                }
                events.push(sse::output_item_done(output_index, &item));
                self.output_items.push((output_index, item));
                events
            }
        }
    }
}

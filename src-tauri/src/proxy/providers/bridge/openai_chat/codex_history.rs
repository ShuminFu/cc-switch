//! Codex (Responses) history folded into Chat Completions messages:
//! reasoning attachment and tool-call grouping.

use super::*;

/// Chat message history being rebuilt from flat Responses items.
///
/// Reasoning items are held as *pending* and attached forward to the next
/// assistant message or tool-call group. A turn boundary (a user message)
/// attaches leftover reasoning back to the previous assistant instead, so it
/// neither leaks into a later turn nor gets lost; the same happens at the end
/// of the input. Thinking models (Kimi, DeepSeek, …) need the reasoning on
/// the right assistant message or multi-turn conversations lose context.
#[derive(Default)]
pub(super) struct ChatHistory {
    pub(super) messages: Vec<Value>,
    pending_tool_calls: Vec<Value>,
    pending_reasoning: Option<String>,
    last_assistant_index: Option<usize>,
}

impl ChatHistory {
    pub(super) fn push(&mut self, message: &Message) {
        match (message.meta.bare, message.blocks()) {
            (
                false,
                [ContentBlock::ToolUse {
                    id,
                    name,
                    input,
                    call,
                }],
            ) => {
                append_unique_reasoning(&mut self.pending_reasoning, call.reasoning.as_deref());
                let arguments = match call.kind {
                    ToolCallKind::Function => {
                        canonicalize_tool_arguments(call.raw_arguments.as_ref())
                    }
                    ToolCallKind::Custom => canonical_json_string(input),
                    ToolCallKind::ToolSearch => call
                        .raw_arguments
                        .as_ref()
                        .map(canonical_json_string)
                        .unwrap_or_else(|| "{}".to_string()),
                };
                self.pending_tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": { "name": name, "arguments": arguments }
                }));
            }
            (
                false,
                [ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    kind,
                    item,
                    ..
                }],
            ) => {
                self.flush_tool_calls();
                let output = match (kind, content) {
                    (ToolOutputKind::Function, Some(Value::String(s))) => {
                        canonicalize_json_string_if_parseable(s)
                    }
                    (ToolOutputKind::Function, Some(v)) => canonical_json_string(v),
                    (ToolOutputKind::Function, None) => String::new(),
                    // Custom / tool-search outputs: the whole item.
                    (_, _) => item.as_ref().map(canonical_json_string).unwrap_or_default(),
                };
                self.messages.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_use_id,
                    "content": output
                }));
            }
            (false, [ContentBlock::Thinking { thinking, .. }]) => {
                append_reasoning(&mut self.pending_reasoning, Some(thinking));
            }
            (true, blocks) => {
                self.flush_tool_calls();
                let role = if message.meta.role_missing {
                    "user"
                } else {
                    chat_role(&message.role)
                };
                let mut chat_message = json!({
                    "role": role,
                    "content": codex_parts_to_chat_content(blocks)
                });
                if role == "assistant" {
                    self.attach_pending_reasoning(&mut chat_message);
                } else {
                    self.attach_pending_reasoning_to_previous_assistant();
                }
                self.push_message(chat_message);
            }
            (false, _) => {
                self.flush_tool_calls();
                if message.meta.role_missing && message.content == MessageContent::Missing {
                    return;
                }
                let role = chat_role(&message.role);
                let content = match &message.content {
                    MessageContent::Missing => Value::Null,
                    MessageContent::Text(text) => json!(text),
                    MessageContent::Blocks(blocks) => codex_parts_to_chat_content(blocks),
                    MessageContent::Opaque(value) => value.clone(),
                };
                let mut chat_message = json!({ "role": role, "content": content });
                if role == "assistant" {
                    append_reasoning(
                        &mut self.pending_reasoning,
                        message.meta.reasoning.as_deref(),
                    );
                    self.attach_pending_reasoning(&mut chat_message);
                } else {
                    self.attach_pending_reasoning_to_previous_assistant();
                }
                self.push_message(chat_message);
            }
        }
    }

    pub(super) fn push_message(&mut self, message: Value) {
        match message.get("role").and_then(|v| v.as_str()) {
            Some("assistant") => self.last_assistant_index = Some(self.messages.len()),
            Some("tool") => {}
            _ => self.last_assistant_index = None,
        }
        self.messages.push(message);
    }

    pub(super) fn flush_tool_calls(&mut self) {
        if self.pending_tool_calls.is_empty() {
            return;
        }
        let mut message = json!({
            "role": "assistant",
            "content": null,
            "tool_calls": std::mem::take(&mut self.pending_tool_calls)
        });
        self.attach_pending_reasoning(&mut message);
        self.last_assistant_index = Some(self.messages.len());
        self.messages.push(message);
    }

    pub(super) fn attach_pending_reasoning(&mut self, message: &mut Value) {
        let Some(reasoning) = self.pending_reasoning.take() else {
            return;
        };
        if reasoning.trim().is_empty() {
            return;
        }
        if let Some(obj) = message.as_object_mut() {
            append_reasoning_content(obj, &reasoning);
        }
    }

    /// Attach leftover reasoning to the previous assistant message (appending
    /// to reasoning it already has). Only for a true tail: the end of the
    /// input, or a turn boundary. The pending reasoning is consumed either
    /// way, never carried into a later assistant message.
    pub(super) fn attach_pending_reasoning_to_previous_assistant(&mut self) {
        let Some(reasoning) = self.pending_reasoning.take() else {
            return;
        };
        let reasoning = reasoning.trim();
        if reasoning.is_empty() {
            return;
        }
        let Some(message) = self
            .last_assistant_index
            .and_then(|index| self.messages.get_mut(index))
        else {
            return;
        };
        if message.get("role").and_then(|v| v.as_str()) != Some("assistant") {
            return;
        }
        if let Some(obj) = message.as_object_mut() {
            append_reasoning_content(obj, reasoning);
        }
    }

    pub(super) fn finish(mut self) -> Vec<Value> {
        self.flush_tool_calls();
        self.attach_pending_reasoning_to_previous_assistant();
        // Thinking models (Kimi/Moonshot, DeepSeek) require non-empty
        // reasoning_content on every assistant tool-call message; when the
        // history has none (cache miss after a restart, ambiguous call id, a
        // turn without thinking) a placeholder avoids "reasoning_content is
        // missing in assistant tool call message". Done last, so real
        // trailing reasoning is never appended to a placeholder. Mirrors
        // the Claude → Chat path.
        for message in self.messages.iter_mut() {
            let is_assistant_tool_call = message.get("role").and_then(|v| v.as_str())
                == Some("assistant")
                && message
                    .get("tool_calls")
                    .and_then(|v| v.as_array())
                    .is_some_and(|calls| !calls.is_empty());
            let Some(obj) = message.as_object_mut().filter(|_| is_assistant_tool_call) else {
                continue;
            };
            let has_reasoning = obj
                .get("reasoning_content")
                .and_then(|v| v.as_str())
                .is_some_and(|text| !text.trim().is_empty());
            if !has_reasoning {
                obj.insert(
                    "reasoning_content".to_string(),
                    Value::String("tool call".to_string()),
                );
            }
        }
        self.messages
    }
}

pub(super) fn append_reasoning(pending: &mut Option<String>, reasoning: Option<&str>) {
    let Some(reasoning) = reasoning.map(str::trim).filter(|r| !r.is_empty()) else {
        return;
    };
    match pending {
        Some(existing) if !existing.is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(reasoning);
        }
        _ => *pending = Some(reasoning.to_string()),
    }
}

/// Like [`append_reasoning`], but skips text already pending (every call of
/// one turn may repeat the turn's reasoning).
pub(super) fn append_unique_reasoning(pending: &mut Option<String>, reasoning: Option<&str>) {
    let Some(reasoning) = reasoning.map(str::trim).filter(|r| !r.is_empty()) else {
        return;
    };
    match pending {
        Some(existing) if existing.contains(reasoning) => {}
        Some(existing) if !existing.is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(reasoning);
        }
        _ => *pending = Some(reasoning.to_string()),
    }
}

/// Responses content parts → Chat content: a string (text parts joined by
/// newlines) unless there is an image / file / audio part, then a part list.
pub(super) fn codex_parts_to_chat_content(blocks: &[ContentBlock]) -> Value {
    let mut chat_parts: Vec<Value> = Vec::new();
    let mut has_non_text_part = false;

    for block in blocks {
        match block {
            ContentBlock::Text { text }
            | ContentBlock::GenericText { text }
            | ContentBlock::Refusal { text }
                if !text.is_empty() =>
            {
                chat_parts.push(json!({ "type": "text", "text": text }));
            }
            ContentBlock::Image { source } => {
                let image_url = source
                    .as_ref()
                    .and_then(|source| source.openai_part.as_ref())
                    .cloned()
                    .unwrap_or(Value::Null);
                let image_url = if image_url.is_object() {
                    image_url
                } else {
                    json!({ "url": image_url.as_str().unwrap_or_default() })
                };
                chat_parts.push(json!({ "type": "image_url", "image_url": image_url }));
                has_non_text_part = true;
            }
            ContentBlock::Document { source, .. } => {
                let Some(part) = source.as_ref().and_then(|s| s.openai_part.as_ref()) else {
                    continue;
                };
                if part.get("file_id").is_none() && part.get("file_data").is_none() {
                    continue;
                }
                let mut file = serde_json::Map::new();
                for key in ["file_id", "file_data", "filename"] {
                    if let Some(value) = part.get(key) {
                        file.insert(key.to_string(), value.clone());
                    }
                }
                chat_parts.push(json!({ "type": "file", "file": file }));
                has_non_text_part = true;
            }
            ContentBlock::Audio { input_audio } => {
                chat_parts.push(json!({ "type": "input_audio", "input_audio": input_audio }));
                has_non_text_part = true;
            }
            _ => {}
        }
    }

    if !has_non_text_part {
        return Value::String(
            chat_parts
                .iter()
                .filter_map(|part| part.get("text").and_then(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    Value::Array(chat_parts)
}

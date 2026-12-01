//! Output-item, tool-call, reasoning and terminal-event handlers of
//! [`ResponsesToAnthropicStream`].

use super::*;

impl ResponsesToAnthropicStream {
    /// `response.output_item.added`
    pub(super) fn on_output_item_added(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(item) = data.get("item") {
            let item_type = item.get("type").and_then(|t| t.as_str()).unwrap_or("");
            if item_type == "function_call" {
                self.has_tool_use = true;
                self.has_substantive_output = true;
                if let Some(index) = self.current_text_index.take() {
                    if self.open_indices.remove(&index) {
                        out.push(StreamEvent::BlockStop { index });
                    }
                    if self.fallback_open_index == Some(index) {
                        self.fallback_open_index = None;
                    }
                }
                // 确保 message_start 已发送
                if !self.has_sent_message_start {
                    out.push(StreamEvent::MessageStart {
                        id: self.message_id.clone().unwrap_or_default(),
                        model: self.current_model.clone().unwrap_or_default(),
                        usage: json!({"input_tokens": 0, "output_tokens": 0}),
                    });
                    self.has_sent_message_start = true;
                }

                let call_id = item.get("call_id").and_then(|i| i.as_str()).unwrap_or("");
                let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let index = if let Some(k) = tool_item_key_from_added(data, item) {
                    if let Some(existing) = self.index_by_key.get(&k).copied() {
                        existing
                    } else {
                        let assigned = self.next_content_index;
                        self.next_content_index += 1;
                        self.index_by_key.insert(k, assigned);
                        assigned
                    }
                } else {
                    let assigned = self.next_content_index;
                    self.next_content_index += 1;
                    assigned
                };
                if let Some(item_id) = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .or_else(|| data.get("item_id").and_then(|v| v.as_str()))
                {
                    self.tool_index_by_item_id
                        .insert(item_id.to_string(), index);
                }
                self.tool_name_by_index.insert(index, name.to_string());
                self.last_tool_index = Some(index);

                if self.open_indices.contains(&index) {
                    return;
                }

                self.tool_args_by_index.insert(index, String::new());

                out.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::ToolUse {
                        id: (call_id).to_string(),
                        name: (name).to_string(),
                        empty_input: false,
                        call: Default::default(),
                    },
                });
                self.open_indices.insert(index);
            } else if item_type == "reasoning" {
                if !self.has_sent_message_start {
                    out.push(StreamEvent::MessageStart {
                        id: self.message_id.clone().unwrap_or_default(),
                        model: self.current_model.clone().unwrap_or_default(),
                        usage: json!({"input_tokens": 0, "output_tokens": 0}),
                    });
                    self.has_sent_message_start = true;
                }

                let index = if let Some(key) = reasoning_item_key(data, Some(item)) {
                    if let Some(existing) = self.index_by_key.get(&key).copied() {
                        existing
                    } else {
                        let assigned = self.next_content_index;
                        self.next_content_index += 1;
                        self.index_by_key.insert(key, assigned);
                        assigned
                    }
                } else {
                    let assigned = self.next_content_index;
                    self.next_content_index += 1;
                    assigned
                };
                if let Some(item_id) = item
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| data.get("item_id").and_then(Value::as_str))
                {
                    self.reasoning_index_by_item_id
                        .insert(item_id.to_string(), index);
                }
                self.reasoning_item_by_index.insert(index, item.clone());
                self.reasoning_text_by_index.entry(index).or_default();
            }
            // message type output_item.added is handled via content_part.added
        }
    }

    /// `response.function_call_arguments.delta`
    pub(super) fn on_function_call_arguments_delta(
        &mut self,
        data: &Value,
        out: &mut Vec<StreamEvent>,
    ) {
        if let Some(delta) = data.get("delta").and_then(|d| d.as_str()) {
            self.has_tool_use = true;
            let item_id = data.get("item_id").and_then(|v| v.as_str());
            let index = if let Some(id) = item_id {
                self.tool_index_by_item_id.get(id).copied()
            } else {
                None
            }
            .or_else(|| {
                tool_item_key_from_event(data).and_then(|k| self.index_by_key.get(&k).copied())
            })
            .or(self.last_tool_index)
            .unwrap_or_else(|| {
                let assigned = self.next_content_index;
                self.next_content_index += 1;
                assigned
            });

            if let Some(id) = item_id {
                self.tool_index_by_item_id.insert(id.to_string(), index);
            }
            if let Some(name) = data.get("name").and_then(Value::as_str) {
                self.tool_name_by_index.insert(index, name.to_string());
            } else {
                self.tool_name_by_index.entry(index).or_default();
            }
            self.last_tool_index = Some(index);

            if !self.open_indices.contains(&index) {
                out.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::ToolUse {
                        id: (data
                            .get("call_id")
                            .and_then(|v| v.as_str())
                            .or(item_id)
                            .unwrap_or(""))
                        .to_string(),
                        name: (data.get("name").and_then(|v| v.as_str()).unwrap_or("")).to_string(),
                        empty_input: false,
                        call: Default::default(),
                    },
                });
                self.open_indices.insert(index);
            }

            self.tool_args_by_index
                .entry(index)
                .or_default()
                .push_str(delta);
            self.tool_had_delta.insert(index);

            if self.tool_name_by_index.get(&index).map(String::as_str) == Some("Read") {
                return;
            }

            out.push(StreamEvent::InputJsonDelta {
                index,
                partial_json: (delta).to_string(),
            });
        }
    }

    /// `response.function_call_arguments.done`
    pub(super) fn on_function_call_arguments_done(
        &mut self,
        data: &Value,
        out: &mut Vec<StreamEvent>,
    ) {
        self.has_tool_use = true;
        let item_id = data.get("item_id").and_then(|v| v.as_str());
        let index = if let Some(id) = item_id {
            self.tool_index_by_item_id.get(id).copied()
        } else {
            None
        }
        .or_else(|| tool_item_key_from_event(data).and_then(|k| self.index_by_key.get(&k).copied()))
        .or(self.last_tool_index);
        if let Some(index) = index {
            if !self.open_indices.remove(&index) {
                return;
            }
            if self.tool_name_by_index.get(&index).map(String::as_str) == Some("Read") {
                let raw = data
                    .get("arguments")
                    .or_else(|| data.pointer("/item/arguments"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        self.tool_args_by_index
                            .get(&index)
                            .cloned()
                            .unwrap_or_default()
                    });
                let sanitized = sanitize_anthropic_tool_use_input_json("Read", &raw);
                if !sanitized.is_empty() {
                    out.push(StreamEvent::InputJsonDelta {
                        index,
                        partial_json: (sanitized).to_string(),
                    });
                }
            } else if !self.tool_had_delta.contains(&index) {
                // Some compatible gateways skip delta events and only
                // provide the complete arguments on the done event.
                if let Some(arguments) = data
                    .get("arguments")
                    .or_else(|| data.pointer("/item/arguments"))
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                {
                    out.push(StreamEvent::InputJsonDelta {
                        index,
                        partial_json: (arguments).to_string(),
                    });
                }
            }
            out.push(StreamEvent::BlockStop { index });
            if let Some(item_id) = item_id {
                self.tool_index_by_item_id.remove(item_id);
            }
            self.tool_name_by_index.remove(&index);
            self.tool_args_by_index.remove(&index);
            self.tool_had_delta.remove(&index);
        }
    }

    /// `response.refusal.done`
    pub(super) fn on_refusal_done(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        let index = self.current_text_index.take().or_else(|| {
            let key = content_part_key(data);
            if let Some(k) = key {
                self.index_by_key.get(&k).copied()
            } else {
                self.fallback_open_index
            }
        });
        if let Some(index) = index {
            if !self.open_indices.remove(&index) {
                return;
            }
            out.push(StreamEvent::BlockStop { index });
            if self.fallback_open_index == Some(index) {
                self.fallback_open_index = None;
            }
        }
    }

    /// `response.reasoning_summary_text.delta` / `response.reasoning_text.delta` / `response.reasoning.delta`
    pub(super) fn on_reasoning_summary_text_delta(
        &mut self,
        data: &Value,
        out: &mut Vec<StreamEvent>,
    ) {
        if let Some(delta) = data
            .get("delta")
            .or_else(|| data.get("text"))
            .and_then(|d| d.as_str())
        {
            if let Some(index) = self.current_text_index.take() {
                if self.open_indices.remove(&index) {
                    out.push(StreamEvent::BlockStop { index });
                }
                if self.fallback_open_index == Some(index) {
                    self.fallback_open_index = None;
                }
            }
            let item_id = data.get("item_id").and_then(Value::as_str);
            let item_key = reasoning_item_key(data, None);
            let is_keyless = item_id.is_none() && item_key.is_none();
            let index = item_id
                .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
                .or_else(|| {
                    item_key
                        .as_ref()
                        .and_then(|key| self.index_by_key.get(key).copied())
                })
                .or_else(|| is_keyless.then_some(self.legacy_reasoning_index).flatten())
                .unwrap_or_else(|| {
                    let assigned = self.next_content_index;
                    self.next_content_index += 1;
                    if let Some(key) = item_key {
                        self.index_by_key.insert(key, assigned);
                    }
                    if let Some(id) = item_id {
                        self.reasoning_index_by_item_id
                            .insert(id.to_string(), assigned);
                    } else if is_keyless {
                        self.legacy_reasoning_index = Some(assigned);
                    }
                    assigned
                });

            if !self.open_indices.contains(&index) {
                out.push(StreamEvent::BlockStart {
                    index,
                    block: StreamBlock::Thinking { source: None },
                });
                self.open_indices.insert(index);
            }

            self.reasoning_text_by_index
                .entry(index)
                .or_default()
                .push_str(delta);

            out.push(StreamEvent::ThinkingDelta {
                index,
                thinking: (delta).to_string(),
            });
        }
    }

    /// `response.reasoning_summary_text.done` / `response.reasoning_text.done`
    pub(super) fn on_reasoning_summary_text_done(
        &mut self,
        data: &Value,
        out: &mut Vec<StreamEvent>,
    ) {
        let item_id = data.get("item_id").and_then(Value::as_str);
        let item_key = reasoning_item_key(data, None);
        let index = item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| {
                item_key
                    .as_ref()
                    .and_then(|key| self.index_by_key.get(key).copied())
            })
            .or_else(|| {
                (item_id.is_none() && item_key.is_none())
                    .then_some(self.legacy_reasoning_index)
                    .flatten()
            });
        if let Some(index) = index {
            let already_emitted = self
                .reasoning_text_by_index
                .get(&index)
                .is_some_and(|value| !value.is_empty());
            if !already_emitted {
                if let Some(text) = data
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                {
                    if !self.open_indices.contains(&index) {
                        out.push(StreamEvent::BlockStart {
                            index,
                            block: StreamBlock::Thinking { source: None },
                        });
                        self.open_indices.insert(index);
                    }
                    self.reasoning_text_by_index
                        .entry(index)
                        .or_default()
                        .push_str(text);
                    out.push(StreamEvent::ThinkingDelta {
                        index,
                        thinking: (text).to_string(),
                    });
                }
            }
        }
    }

    /// `response.reasoning.done`
    pub(super) fn on_reasoning_done(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        let item_id = data.get("item_id").and_then(Value::as_str);
        let item_key = reasoning_item_key(data, None);
        let index = item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| {
                item_key
                    .as_ref()
                    .and_then(|key| self.index_by_key.get(key).copied())
            })
            .or_else(|| {
                (item_id.is_none() && item_key.is_none())
                    .then_some(self.legacy_reasoning_index)
                    .flatten()
            });
        if let Some(index) = index {
            if self.open_indices.remove(&index) {
                out.push(StreamEvent::BlockStop { index });
            }
            if self.legacy_reasoning_index == Some(index) {
                self.legacy_reasoning_index = None;
            }
        }
    }

    /// `response.completed` / `response.incomplete`
    pub(super) fn on_completed(
        &mut self,
        event_name: &str,
        data: &Value,
        out: &mut Vec<StreamEvent>,
    ) {
        let response_obj = response_object_from_event(data);
        if matches!(
            response_obj.get("status").and_then(Value::as_str),
            Some("failed" | "cancelled")
        ) || response_obj
            .get("error")
            .is_some_and(|error| !error.is_null())
        {
            let (message, error_type) = responses_error_details(
                data,
                "Responses upstream returned a failed terminal response",
            );
            out.push(anthropic_error_sse(&message, &error_type));
            self.terminated = true;
            return;
        }
        if !self.has_sent_message_start {
            if let Some(id) = response_obj.get("id").and_then(Value::as_str) {
                self.message_id = Some(id.to_string());
            }
            if let Some(model) = response_obj.get("model").and_then(Value::as_str) {
                self.current_model = Some(model.to_string());
            }
            out.push(StreamEvent::MessageStart {
                id: self.message_id.clone().unwrap_or_default(),
                model: self.current_model.clone().unwrap_or_default(),
                usage: json!({"input_tokens": 0, "output_tokens": 0}),
            });
            self.has_sent_message_start = true;
        } else if self.message_id.is_none() {
            // The message started before the id was known (no
            // response.created). Anthropic SSE cannot amend it, but a folded
            // (non-streaming) response takes it from here (REF-20).
            out.push(StreamEvent::MessageUpdate {
                id: response_obj
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                model: response_obj
                    .get("model")
                    .and_then(Value::as_str)
                    .filter(|model| !model.is_empty())
                    .map(str::to_string),
                created_at: None,
                usage: None,
            });
        }
        let terminal_status =
            response_obj
                .get("status")
                .and_then(Value::as_str)
                .or(match event_name {
                    "response.incomplete" => Some("incomplete"),
                    "response.completed" => Some("completed"),
                    _ => None,
                });
        let stop_reason = StopReason::from_responses_status(
            terminal_status,
            self.has_tool_use,
            response_obj
                .pointer("/incomplete_details/reason")
                .and_then(|r| r.as_str()),
        );

        // Best effort: close any dangling blocks before message_delta/message_stop.
        if !self.open_indices.is_empty() {
            let mut remaining: Vec<u32> = self.open_indices.iter().copied().collect();
            remaining.sort_unstable();
            for index in remaining {
                out.push(StreamEvent::BlockStop { index });
                self.open_indices.remove(&index);
            }
        }
        self.fallback_open_index = None;

        // Defensive: Always build usage_json, even if usage field missing
        // Some() wrapper with fallback to {} ensures build_anthropic_usage_from_responses
        // always receives valid input, preventing null pointer errors in VSCode Extension
        let usage_json = build_anthropic_usage_from_responses(Some(
            response_obj.get("usage").unwrap_or(&json!({})),
        ));

        // Emit message_delta (with usage + stop_reason)
        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_delta");
        out.push(StreamEvent::MessageDelta {
            stop_reason,
            usage: usage_json,
        });

        // Emit message_stop
        log::debug!("[Claude/Responses] >>> Anthropic SSE: message_stop");
        out.push(StreamEvent::MessageStop);
        self.terminated = true;
    }

    /// `response.failed` / `error`
    pub(super) fn on_failed(&mut self, event_name: &str, data: &Value, out: &mut Vec<StreamEvent>) {
        let (message, error_type) = responses_error_details(
            data,
            if event_name == "response.failed" {
                "Responses upstream reported response.failed"
            } else {
                "Responses upstream emitted an error event"
            },
        );
        out.push(anthropic_error_sse(&message, &error_type));
        self.terminated = true;
    }

    /// `response.output_text.done`
    pub(super) fn on_output_text_done(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some(index) = self.current_text_index.take() {
            if self.open_indices.remove(&index) {
                out.push(StreamEvent::BlockStop { index });
            }
            if self.fallback_open_index == Some(index) {
                self.fallback_open_index = None;
            }
        }
    }

    /// `response.output_item.done`
    pub(super) fn on_output_item_done(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        let Some(item) = data.get("item") else {
            return;
        };
        match item.get("type").and_then(Value::as_str) {
            Some("function_call") => {
                self.has_tool_use = true;
                let item_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| data.get("item_id").and_then(Value::as_str));
                let index = item_id
                    .and_then(|id| self.tool_index_by_item_id.get(id).copied())
                    .or_else(|| {
                        tool_item_key_from_event(data)
                            .and_then(|key| self.index_by_key.get(&key).copied())
                    })
                    .or(self.last_tool_index);
                if let Some(index) = index.filter(|value| self.open_indices.contains(value)) {
                    let name = self
                        .tool_name_by_index
                        .get(&index)
                        .map(String::as_str)
                        .unwrap_or("");
                    if !self.tool_had_delta.contains(&index) || name == "Read" {
                        let raw = item
                            .get("arguments")
                            .and_then(Value::as_str)
                            .filter(|value| !value.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| {
                                self.tool_args_by_index
                                    .get(&index)
                                    .cloned()
                                    .unwrap_or_default()
                            });
                        let arguments = if name == "Read" {
                            sanitize_anthropic_tool_use_input_json(name, &raw)
                        } else {
                            raw
                        };
                        if !arguments.is_empty() {
                            out.push(StreamEvent::InputJsonDelta {
                                index,
                                partial_json: (arguments).to_string(),
                            });
                        }
                    }
                    self.open_indices.remove(&index);
                    out.push(StreamEvent::BlockStop { index });
                    if let Some(id) = item_id {
                        self.tool_index_by_item_id.remove(id);
                    }
                    self.tool_name_by_index.remove(&index);
                    self.tool_args_by_index.remove(&index);
                    self.tool_had_delta.remove(&index);
                }
            }
            Some("reasoning") => {
                let item_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| data.get("item_id").and_then(Value::as_str));
                let index = item_id
                    .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
                    .or_else(|| {
                        reasoning_item_key(data, Some(item))
                            .and_then(|key| self.index_by_key.get(&key).copied())
                    })
                    .unwrap_or_else(|| {
                        let assigned = self.next_content_index;
                        self.next_content_index += 1;
                        assigned
                    });
                self.reasoning_item_by_index.insert(index, item.clone());

                let final_item = self
                    .reasoning_item_by_index
                    .get(&index)
                    .cloned()
                    .unwrap_or_else(|| item.clone());
                let full_text = reasoning_summary_text(&final_item);
                let emitted_text = self
                    .reasoning_text_by_index
                    .get(&index)
                    .cloned()
                    .unwrap_or_default();
                if emitted_text.is_empty() && !full_text.is_empty() {
                    out.push(StreamEvent::BlockStart {
                        index,
                        block: StreamBlock::Thinking { source: None },
                    });
                    self.open_indices.insert(index);
                    out.push(StreamEvent::ThinkingDelta {
                        index,
                        thinking: (full_text).to_string(),
                    });
                }

                let encrypted = final_item
                    .get("encrypted_content")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty());
                if encrypted {
                    if let Some(envelope) = encode_openai_reasoning_item(&final_item) {
                        if self.open_indices.contains(&index) {
                            out.push(StreamEvent::SignatureDelta {
                                index,
                                signature: (envelope).to_string(),
                            });
                        } else {
                            out.push(StreamEvent::BlockStart {
                                index,
                                block: StreamBlock::RedactedThinking {
                                    data: (envelope).to_string(),
                                    source: None,
                                },
                            });
                            self.open_indices.insert(index);
                        }
                    }
                }
                if self.open_indices.remove(&index) {
                    out.push(StreamEvent::BlockStop { index });
                }
                if let Some(id) = item_id {
                    self.reasoning_index_by_item_id.remove(id);
                }
                self.reasoning_item_by_index.remove(&index);
                self.reasoning_text_by_index.remove(&index);
            }
            _ => {}
        }
    }

    /// The upstream ended without a terminal event.
    pub(super) fn finish_truncated(&mut self, out: &mut Vec<StreamEvent>) {
        let has_open_tool = self.open_indices.iter().any(|index| {
            self.tool_name_by_index.contains_key(index)
                || self.tool_args_by_index.contains_key(index)
        });
        let has_open_reasoning = self.open_indices.iter().any(|index| {
            self.reasoning_item_by_index.contains_key(index)
                || self.reasoning_text_by_index.contains_key(index)
                || self.legacy_reasoning_index == Some(*index)
        });

        if self.has_substantive_output && !has_open_tool && !has_open_reasoning {
            // Text-only partial output is safe to expose as a max-token style
            // incomplete turn. Close blocks before the terminal events.
            let mut remaining: Vec<u32> = self.open_indices.iter().copied().collect();
            remaining.sort_unstable();
            for index in remaining {
                out.push(StreamEvent::BlockStop { index });
            }
            if !self.has_sent_message_start {
                out.push(StreamEvent::MessageStart {
                    id: self.message_id.clone().unwrap_or_default(),
                    model: self.current_model.clone().unwrap_or_default(),
                    usage: json!({"input_tokens": 0, "output_tokens": 0}),
                });
            }
            out.push(StreamEvent::MessageDelta {
                stop_reason: Some(StopReason::MaxTokens),
                usage: json!({"input_tokens": 0, "output_tokens": 0}),
            });
            out.push(StreamEvent::MessageStop);
        } else {
            // A truncated tool/reasoning block cannot be safely finalized: tool
            // JSON may be partial and thinking may be missing its signature.
            out.push(anthropic_error_sse(
                "Responses upstream stream ended before a terminal event",
                "stream_truncated",
            ));
        }
    }
}

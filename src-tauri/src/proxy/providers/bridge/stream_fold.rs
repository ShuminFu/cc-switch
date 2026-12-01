//! Folds a decoded stream back into one response (REF-20).
//!
//! The SSE → JSON aggregators (an upstream that streams a `stream:false`
//! request) run the same REF-04 stream decoder as the streaming path and fold
//! its [`StreamEvent`]s here into an IR [`Response`], which the target codec
//! then encodes like any non-streaming response. This is the inverse of
//! replaying a [`Response`] as a stream (`streaming_responses.rs`).

use super::ir::{ContentBlock, Response, StopReason, StreamBlock, StreamEvent, ToolCallExt, Usage};
use serde_json::Value;

/// Why a folded stream is not a usable response.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FoldError {
    /// The decoder reported an upstream / stream error.
    Upstream { error_type: String, message: String },
    /// The stream never started a message.
    NoMessage,
}

#[derive(Debug)]
enum FoldBlock {
    Text(String),
    Thinking {
        text: String,
        signature: Option<String>,
        source: Option<Value>,
    },
    ToolUse {
        id: String,
        name: String,
        call: ToolCallExt,
        partial_json: String,
        /// Final arguments reported by `ToolCallDone`, which win over the
        /// streamed fragments.
        arguments: Option<String>,
    },
    RedactedThinking {
        data: String,
        source: Option<Value>,
    },
}

/// Accumulates [`StreamEvent`]s. Usage payloads stay in the decoder's target
/// shape until [`StreamFold::finish`] converts them.
#[derive(Debug, Default)]
pub(crate) struct StreamFold {
    started: bool,
    id: Option<String>,
    model: Option<String>,
    created_at: Option<u64>,
    usage: Option<Value>,
    blocks: Vec<(u32, FoldBlock)>,
    stop_reason: Option<StopReason>,
    error: Option<FoldError>,
}

impl StreamFold {
    fn block_mut(&mut self, index: u32) -> Option<&mut FoldBlock> {
        self.blocks
            .iter_mut()
            .rev()
            .find(|(i, _)| *i == index)
            .map(|(_, block)| block)
    }

    fn set_meta(&mut self, id: Option<&str>, model: Option<&str>) {
        if let Some(id) = id.filter(|id| !id.is_empty()) {
            self.id = Some(id.to_string());
        }
        if let Some(model) = model.filter(|model| !model.is_empty()) {
            self.model = Some(model.to_string());
        }
    }

    /// Apply one decoded event. Events after an error are ignored.
    pub(crate) fn apply(&mut self, event: &StreamEvent) {
        if self.error.is_some() {
            return;
        }
        match event {
            StreamEvent::MessageStart { id, model, usage } => {
                self.started = true;
                self.set_meta(Some(id), Some(model));
                if !usage.is_null() {
                    self.usage = Some(usage.clone());
                }
            }
            StreamEvent::MessageUpdate {
                id,
                model,
                created_at,
                usage,
            } => {
                self.set_meta(id.as_deref(), model.as_deref());
                if created_at.is_some() {
                    self.created_at = *created_at;
                }
                if let Some(usage) = usage {
                    self.usage = Some(usage.clone());
                }
            }
            StreamEvent::BlockStart { index, block } => {
                let block = match block {
                    StreamBlock::Text => FoldBlock::Text(String::new()),
                    StreamBlock::Thinking { source } => FoldBlock::Thinking {
                        text: String::new(),
                        signature: None,
                        source: source.clone(),
                    },
                    StreamBlock::ToolUse { id, name, call, .. } => FoldBlock::ToolUse {
                        id: id.clone(),
                        name: name.clone(),
                        call: call.clone(),
                        partial_json: String::new(),
                        arguments: None,
                    },
                    StreamBlock::RedactedThinking { data, source } => FoldBlock::RedactedThinking {
                        data: data.clone(),
                        source: source.clone(),
                    },
                };
                self.blocks.push((*index, block));
            }
            StreamEvent::BlockPrefill { index, text } | StreamEvent::TextDelta { index, text } => {
                match self.block_mut(*index) {
                    Some(FoldBlock::Text(buf)) => buf.push_str(text),
                    Some(FoldBlock::Thinking { text: buf, .. }) => buf.push_str(text),
                    _ => {}
                }
            }
            StreamEvent::ThinkingDelta { index, thinking } => {
                if let Some(FoldBlock::Thinking { text, .. }) = self.block_mut(*index) {
                    text.push_str(thinking);
                }
            }
            StreamEvent::InputJsonDelta {
                index,
                partial_json,
            } => {
                if let Some(FoldBlock::ToolUse {
                    partial_json: buf, ..
                }) = self.block_mut(*index)
                {
                    buf.push_str(partial_json);
                }
            }
            StreamEvent::SignatureDelta { index, signature } => {
                if let Some(FoldBlock::Thinking { signature: sig, .. }) = self.block_mut(*index) {
                    *sig = Some(signature.clone());
                }
            }
            StreamEvent::ToolCallDone {
                index, arguments, ..
            } => {
                if let Some(FoldBlock::ToolUse {
                    arguments: args, ..
                }) = self.block_mut(*index)
                {
                    *args = Some(arguments.clone());
                }
            }
            StreamEvent::BlockStop { .. } => {}
            StreamEvent::MessageDelta { stop_reason, usage } => {
                if stop_reason.is_some() {
                    self.stop_reason = *stop_reason;
                }
                if !usage.is_null() {
                    self.usage = Some(usage.clone());
                }
            }
            StreamEvent::MessageStop => {}
            StreamEvent::Error {
                error_type,
                message,
            } => {
                self.error = Some(FoldError::Upstream {
                    error_type: error_type.clone(),
                    message: message.clone(),
                });
            }
        }
    }

    /// Apply every event in order.
    pub(crate) fn apply_all<'a>(&mut self, events: impl IntoIterator<Item = &'a StreamEvent>) {
        for event in events {
            self.apply(event);
        }
    }

    /// The folded response. `usage` turns the decoder's last usage payload
    /// (target-shaped, `None` when it reported none) into IR usage; a tool
    /// call's input is its final arguments parsed as JSON (an empty or
    /// unparsable argument string becomes `{}`).
    pub(crate) fn finish(
        self,
        usage: impl FnOnce(Option<Value>) -> Usage,
    ) -> Result<Response, FoldError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if !self.started {
            return Err(FoldError::NoMessage);
        }
        let content = self
            .blocks
            .into_iter()
            .map(|(_, block)| match block {
                FoldBlock::Text(text) => ContentBlock::Text { text },
                FoldBlock::Thinking {
                    text,
                    signature,
                    mut source,
                } => {
                    // An Anthropic source block is carried opaquely: it must
                    // hold the finished text and signature, as the decoded
                    // non-streaming block would.
                    if let Some(block) = source
                        .as_mut()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("thinking"))
                    {
                        block["thinking"] = Value::String(text.clone());
                        if let Some(signature) = &signature {
                            block["signature"] = Value::String(signature.clone());
                        }
                    }
                    ContentBlock::Thinking {
                        thinking: text,
                        signature,
                        source,
                    }
                }
                FoldBlock::ToolUse {
                    id,
                    name,
                    call,
                    partial_json,
                    arguments,
                } => {
                    let arguments = arguments.unwrap_or(partial_json);
                    let input = serde_json::from_str::<Value>(&arguments)
                        .ok()
                        .filter(Value::is_object)
                        .unwrap_or_else(|| Value::Object(Default::default()));
                    ContentBlock::ToolUse {
                        id,
                        name,
                        input,
                        call,
                    }
                }
                FoldBlock::RedactedThinking { data, source } => {
                    ContentBlock::RedactedThinking { data, source }
                }
            })
            .collect();
        Ok(Response {
            id: self.id,
            model: self.model.unwrap_or_default(),
            created_at: self.created_at,
            content,
            stop_reason: self.stop_reason,
            usage: usage(self.usage),
            output_item_ids: Default::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn anthropic_usage(usage: Option<Value>) -> Usage {
        Usage::AnthropicJson(usage.unwrap_or(Value::Null))
    }

    #[test]
    fn folds_text_thinking_and_tool_blocks() {
        let mut fold = StreamFold::default();
        fold.apply_all(&[
            StreamEvent::MessageStart {
                id: "msg_1".into(),
                model: "m".into(),
                usage: json!({"input_tokens": 3, "output_tokens": 0}),
            },
            StreamEvent::BlockStart {
                index: 0,
                block: StreamBlock::Thinking { source: None },
            },
            StreamEvent::ThinkingDelta {
                index: 0,
                thinking: "hm".into(),
            },
            StreamEvent::SignatureDelta {
                index: 0,
                signature: "sig".into(),
            },
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::BlockStart {
                index: 1,
                block: StreamBlock::Text,
            },
            StreamEvent::TextDelta {
                index: 1,
                text: "hi".into(),
            },
            StreamEvent::BlockStart {
                index: 2,
                block: StreamBlock::ToolUse {
                    id: "t".into(),
                    name: "f".into(),
                    empty_input: true,
                    call: Default::default(),
                },
            },
            StreamEvent::InputJsonDelta {
                index: 2,
                partial_json: "{\"a\":".into(),
            },
            StreamEvent::InputJsonDelta {
                index: 2,
                partial_json: "1}".into(),
            },
            StreamEvent::MessageDelta {
                stop_reason: Some(StopReason::ToolUse),
                usage: json!({"input_tokens": 3, "output_tokens": 5}),
            },
            StreamEvent::MessageStop,
        ]);
        let response = fold.finish(anthropic_usage).unwrap();
        assert_eq!(response.id.as_deref(), Some("msg_1"));
        assert_eq!(response.stop_reason, Some(StopReason::ToolUse));
        assert_eq!(response.content.len(), 3);
        assert_eq!(
            response.content[2],
            ContentBlock::ToolUse {
                id: "t".into(),
                name: "f".into(),
                input: json!({"a": 1}),
                call: Default::default(),
            }
        );
        assert_eq!(
            response.usage,
            Usage::AnthropicJson(json!({"input_tokens": 3, "output_tokens": 5}))
        );
    }

    #[test]
    fn an_error_event_fails_the_fold() {
        let mut fold = StreamFold::default();
        fold.apply(&StreamEvent::MessageStart {
            id: String::new(),
            model: String::new(),
            usage: Value::Null,
        });
        fold.apply(&StreamEvent::Error {
            error_type: "api_error".into(),
            message: "boom".into(),
        });
        assert_eq!(
            fold.finish(anthropic_usage),
            Err(FoldError::Upstream {
                error_type: "api_error".into(),
                message: "boom".into()
            })
        );
        assert_eq!(
            StreamFold::default().finish(anthropic_usage),
            Err(FoldError::NoMessage)
        );
    }
}

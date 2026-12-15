//! One reading of a Chat Completions stream chunk (CCS-297), shared by the
//! buffered aggregator (`handlers::chat_sse_to_response_value`) and the
//! streaming Chat → Responses converter (`streaming_codex_chat`).
//!
//! It holds the quirks both readers must handle the same way: placeholder
//! envelope values, placeholder error fields (C12), `event: error` frames
//! (C18), delta-or-message payload selection (C3), refusal (C15), reasoning in
//! every field shape, tool-call deltas with the position fallback for a
//! missing index, object-shaped arguments (C16) and the legacy
//! `function_call` (C17). Which choice a reader takes and whether a message
//! snapshot may still replace streamed deltas stay with the reader.

use serde_json::Value;

use super::codex_chat_common::{error_event_message, extract_reasoning_field_text};

/// Whether an envelope value (`id`, `model`, `created`) is real rather than a
/// placeholder: null, an empty string and the number 0 (float 0.0 included)
/// are placeholders. Azure's content-filter prelude chunk carries ""/0, which
/// must not pin the envelope.
pub(crate) fn envelope_value_meaningful(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    }
}

/// A Chat Completions stream chunk (the JSON of one SSE `data:` field) with
/// the frame's event name.
#[derive(Clone, Copy)]
pub(crate) struct ChatChunkView<'a> {
    event_name: Option<&'a str>,
    chunk: &'a Value,
}

impl<'a> ChatChunkView<'a> {
    pub(crate) fn new(event_name: Option<&'a str>, chunk: &'a Value) -> Self {
        Self { event_name, chunk }
    }

    /// An `event: error` frame: an error whatever its data holds (C18).
    pub(crate) fn is_error_event(&self) -> bool {
        self.event_name
            .is_some_and(|name| name.eq_ignore_ascii_case("error"))
    }

    /// The chunk's non-null `error` field.
    pub(crate) fn error_field(&self) -> Option<&'a Value> {
        self.chunk.get("error").filter(|error| !error.is_null())
    }

    /// The reportable error message: the `error` field's, else (for an
    /// `event: error` frame) the chunk's own. Placeholder error fields (`{}`,
    /// `false`, `{"message":""}`) have none, so a data chunk carrying one is
    /// not an error (C12).
    pub(crate) fn error_message(&self) -> Option<String> {
        self.error_field()
            .and_then(error_event_message)
            .or_else(|| {
                self.is_error_event()
                    .then(|| error_event_message(self.chunk))
                    .flatten()
            })
    }

    /// A `base_resp` envelope (MiniMax and others) with a non-zero status
    /// code; successful chunks often carry status_code 0. Only the streaming
    /// converter treats it as an error so far.
    pub(crate) fn base_resp_failed(&self) -> bool {
        self.chunk
            .pointer("/base_resp/status_code")
            .and_then(Value::as_i64)
            .is_some_and(|code| code != 0)
    }

    /// An envelope field (`id`, `model`, `created`) unless it is a
    /// placeholder (see [`envelope_value_meaningful`]).
    pub(crate) fn envelope(&self, key: &str) -> Option<&'a Value> {
        self.chunk
            .get(key)
            .filter(|value| envelope_value_meaningful(value))
    }

    /// `usage`, which OpenAI sends non-null on the final chunk only.
    pub(crate) fn usage(&self) -> Option<&'a Value> {
        self.chunk.get("usage").filter(|usage| !usage.is_null())
    }

    fn choices(&self) -> impl Iterator<Item = &'a Value> {
        self.chunk
            .get("choices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    }

    /// The first choice (the streaming converter's pick).
    pub(crate) fn first_choice(&self) -> Option<ChatChoiceView<'a>> {
        self.choices().next().map(ChatChoiceView)
    }

    /// The choice with index 0, a missing index counting as 0 (the
    /// aggregator's pick: the proxy only asks for one choice).
    pub(crate) fn choice_zero(&self) -> Option<ChatChoiceView<'a>> {
        self.choices()
            .find(|choice| choice.get("index").and_then(Value::as_u64).unwrap_or(0) == 0)
            .map(ChatChoiceView)
    }
}

/// One choice of a Chat Completions chunk.
#[derive(Clone, Copy)]
pub(crate) struct ChatChoiceView<'a>(&'a Value);

impl<'a> ChatChoiceView<'a> {
    /// A non-null `finish_reason`.
    pub(crate) fn finish_reason(&self) -> Option<&'a Value> {
        self.0.get("finish_reason").filter(|value| !value.is_null())
    }

    /// The payload to read (C3): a non-empty `delta`; else, when
    /// `accept_message`, the `message` snapshot a fake-stream relay sends as
    /// one frame (sometimes next to an empty `delta: {}`); else the `delta` of
    /// a finish-only chunk.
    pub(crate) fn payload(&self, accept_message: bool) -> Option<ChatPayload<'a>> {
        let delta = self.0.get("delta");
        if delta
            .and_then(Value::as_object)
            .is_some_and(|delta| !delta.is_empty())
        {
            return delta.map(ChatPayload::delta);
        }
        if accept_message {
            if let Some(message) = self.0.get("message") {
                return Some(ChatPayload {
                    value: message,
                    is_message: true,
                });
            }
        }
        delta.map(ChatPayload::delta)
    }
}

/// The `delta` or `message` object a choice carries.
#[derive(Clone, Copy)]
pub(crate) struct ChatPayload<'a> {
    pub(crate) value: &'a Value,
    /// A full `message` snapshot rather than a delta.
    pub(crate) is_message: bool,
}

impl<'a> ChatPayload<'a> {
    fn delta(value: &'a Value) -> Self {
        Self {
            value,
            is_message: false,
        }
    }

    /// The visible text: `content` (a string, or the text or refusal of each
    /// part) followed by `refusal`, OpenAI's refusal shape (C15).
    pub(crate) fn visible_text(&self) -> String {
        let mut text = String::new();
        match self.value.get("content") {
            Some(Value::String(content)) => text.push_str(content),
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(part_text) = part.get("text").and_then(Value::as_str) {
                        text.push_str(part_text);
                    } else if let Some(refusal) = part.get("refusal").and_then(Value::as_str) {
                        text.push_str(refusal);
                    }
                }
            }
            _ => {}
        }
        if let Some(refusal) = self.value.get("refusal").and_then(Value::as_str) {
            text.push_str(refusal);
        }
        text
    }

    /// Reasoning in any field shape (reasoning_content, reasoning as a string
    /// or object, reasoning_details).
    pub(crate) fn reasoning(&self) -> Option<String> {
        extract_reasoning_field_text(self.value)
    }

    /// The tool-call deltas: `tool_calls`, where a missing index falls back to
    /// the call's position so parallel calls in one delta stay apart, or a
    /// legacy `function_call` as call 0 (C17).
    pub(crate) fn tool_calls(&self) -> Vec<ChatToolCallDelta> {
        if let Some(calls) = self.value.get("tool_calls").and_then(Value::as_array) {
            calls
                .iter()
                .enumerate()
                .map(|(position, call)| {
                    ChatToolCallDelta::read(
                        call.get("index"),
                        call.get("id"),
                        call.get("function").unwrap_or(&Value::Null),
                        position,
                    )
                })
                .collect()
        } else if let Some(function_call) = self
            .value
            .get("function_call")
            .filter(|value| !value.is_null())
        {
            vec![ChatToolCallDelta::read(
                None,
                function_call.get("id"),
                function_call,
                0,
            )]
        } else {
            Vec::new()
        }
    }
}

/// One tool-call delta. OpenAI streams a call's id and name in its first
/// delta and the arguments in fragments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChatToolCallDelta {
    pub(crate) index: usize,
    /// A non-empty id.
    pub(crate) id: Option<String>,
    /// A non-empty function name.
    pub(crate) name: Option<String>,
    /// The arguments fragment. Object or array arguments, which message
    /// snapshots sometimes carry, are serialized (C16).
    pub(crate) arguments: String,
}

impl ChatToolCallDelta {
    fn read(
        index: Option<&Value>,
        id: Option<&Value>,
        function: &Value,
        fallback_index: usize,
    ) -> Self {
        let non_empty = |value: Option<&Value>| {
            value
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        Self {
            index: index
                .and_then(Value::as_u64)
                .map(|index| index as usize)
                .unwrap_or(fallback_index),
            id: non_empty(id),
            name: non_empty(function.get("name")),
            arguments: match function.get("arguments") {
                Some(Value::String(arguments)) => arguments.clone(),
                Some(value @ (Value::Object(_) | Value::Array(_))) => {
                    serde_json::to_string(value).unwrap_or_default()
                }
                _ => String::new(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn placeholder_errors_are_not_errors_but_error_events_are() {
        for placeholder in [
            json!(null),
            json!({}),
            json!(false),
            json!({ "message": "" }),
        ] {
            let chunk = json!({ "error": placeholder, "choices": [] });
            assert_eq!(ChatChunkView::new(None, &chunk).error_message(), None);
        }
        let chunk = json!({ "message": "quota" });
        let view = ChatChunkView::new(Some("ERROR"), &chunk);
        assert!(view.is_error_event());
        assert_eq!(view.error_message().as_deref(), Some("quota"));
        let chunk = json!({ "base_resp": { "status_code": 1004 } });
        assert!(ChatChunkView::new(None, &chunk).base_resp_failed());
    }

    #[test]
    fn envelope_placeholders_are_skipped() {
        let chunk = json!({ "id": "", "created": 0.0, "model": "m" });
        let view = ChatChunkView::new(None, &chunk);
        assert_eq!(view.envelope("id"), None);
        assert_eq!(view.envelope("created"), None);
        assert_eq!(view.envelope("model"), Some(&json!("m")));
    }

    #[test]
    fn choice_picks_differ_only_for_a_leading_non_zero_index() {
        let chunk = json!({ "choices": [{ "index": 1, "delta": {} }, { "delta": {} }] });
        let view = ChatChunkView::new(None, &chunk);
        assert_eq!(view.first_choice().map(|c| c.0), Some(&chunk["choices"][0]));
        assert_eq!(view.choice_zero().map(|c| c.0), Some(&chunk["choices"][1]));
    }

    #[test]
    fn an_empty_delta_yields_to_the_message_snapshot_when_accepted() {
        let choice = json!({ "delta": {}, "message": { "content": "hi" } });
        let view = ChatChoiceView(&choice);
        let accepted = view.payload(true).expect("payload");
        assert!(accepted.is_message);
        assert_eq!(accepted.visible_text(), "hi");
        let refused = view.payload(false).expect("payload");
        assert!(!refused.is_message);
        assert_eq!(refused.visible_text(), "");
    }

    #[test]
    fn visible_text_reads_parts_and_refusal() {
        let payload = json!({
            "content": [{ "type": "text", "text": "a" }, { "type": "refusal", "refusal": "b" }],
            "refusal": "c"
        });
        assert_eq!(ChatPayload::delta(&payload).visible_text(), "abc");
    }

    #[test]
    fn tool_calls_fall_back_to_position_and_read_legacy_function_call() {
        let payload = json!({ "tool_calls": [
            { "id": "a", "function": { "name": "x", "arguments": "{}" } },
            { "id": "", "function": { "name": "y", "arguments": { "k": 1 } } }
        ]});
        assert_eq!(
            ChatPayload::delta(&payload).tool_calls(),
            vec![
                ChatToolCallDelta {
                    index: 0,
                    id: Some("a".into()),
                    name: Some("x".into()),
                    arguments: "{}".into(),
                },
                ChatToolCallDelta {
                    index: 1,
                    id: None,
                    name: Some("y".into()),
                    arguments: r#"{"k":1}"#.into(),
                },
            ]
        );
        let legacy = json!({ "function_call": { "name": "f", "arguments": "{\"a\":1}" } });
        assert_eq!(
            ChatPayload::delta(&legacy).tool_calls(),
            vec![ChatToolCallDelta {
                index: 0,
                id: None,
                name: Some("f".into()),
                arguments: "{\"a\":1}".into(),
            }]
        );
    }
}

use crate::proxy::error::ProxyError;
use serde_json::{json, Map, Value};

const THINK_OPEN_TAG: &str = "<think>";
const THINK_CLOSE_TAG: &str = "</think>";

// 穷举上游可能的 reasoning 回传字段，优先级：reasoning_content > reasoning(字符串/对象) > reasoning_details。
// 不依赖 provider meta 的 outputFormat 声明，因此对各家 Chat 兼容接口都能兜底提取。
pub(crate) fn extract_reasoning_field_text(value: &Value) -> Option<String> {
    extract_reasoning_from_fields(
        value.get("reasoning_content"),
        value.get("reasoning"),
        value.get("reasoning_details"),
    )
}

/// [`extract_reasoning_field_text`] for callers that already hold the three
/// reasoning fields separately (e.g. typed stream deltas).
pub(crate) fn extract_reasoning_from_fields(
    reasoning_content: Option<&Value>,
    reasoning: Option<&Value>,
    reasoning_details: Option<&Value>,
) -> Option<String> {
    for field in [reasoning_content, reasoning] {
        if let Some(text) = field.and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(reasoning) = reasoning {
        for key in ["content", "text", "summary"] {
            if let Some(text) = reasoning.get(key).and_then(|v| v.as_str()) {
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }

    if let Some(details) = reasoning_details {
        if let Some(text) = extract_reasoning_details_text(details) {
            return Some(text);
        }
    }

    None
}

fn extract_reasoning_details_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => (!text.is_empty()).then(|| text.to_string()),
        Value::Array(parts) => {
            let text = parts
                .iter()
                .filter_map(extract_reasoning_detail_part_text)
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            (!text.is_empty()).then_some(text)
        }
        Value::Object(_) => extract_reasoning_detail_part_text(value),
        _ => None,
    }
}

fn extract_reasoning_detail_part_text(value: &Value) -> Option<String> {
    for key in ["text", "content", "summary"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(parts) = value.get("parts").and_then(|v| v.as_array()) {
        let text = parts
            .iter()
            .filter_map(extract_reasoning_detail_part_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        return (!text.is_empty()).then_some(text);
    }

    None
}

pub(crate) fn extract_reasoning_summary_text(value: &Value) -> Option<String> {
    for key in ["reasoning_content", "content", "text"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    let summary = value.get("summary")?;
    if let Some(text) = summary.as_str() {
        return (!text.is_empty()).then(|| text.to_string());
    }

    let parts = summary.as_array()?;
    let text = parts
        .iter()
        .filter_map(|part| {
            part.get("text")
                .and_then(|v| v.as_str())
                .or_else(|| part.get("content").and_then(|v| v.as_str()))
                .or_else(|| part.as_str())
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");

    (!text.is_empty()).then_some(text)
}

pub(crate) fn append_reasoning_content(message: &mut Map<String, Value>, reasoning: &str) -> bool {
    let reasoning = reasoning.trim();
    if reasoning.is_empty() {
        return false;
    }

    match message.get_mut("reasoning_content") {
        Some(Value::String(existing)) if !existing.is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(reasoning);
        }
        _ => {
            message.insert(
                "reasoning_content".to_string(),
                Value::String(reasoning.to_string()),
            );
        }
    }
    true
}

pub(crate) fn attach_reasoning_content_field(item: &mut Value, reasoning: &str) -> bool {
    let reasoning = reasoning.trim();
    if reasoning.is_empty() {
        return false;
    }

    if let Some(obj) = item.as_object_mut() {
        obj.insert(
            "reasoning_content".to_string(),
            Value::String(reasoning.to_string()),
        );
        return true;
    }

    false
}

pub(crate) fn attach_optional_reasoning_content_field(
    item: &mut Value,
    reasoning: Option<&str>,
) -> bool {
    let Some(reasoning) = reasoning else {
        return false;
    };
    attach_reasoning_content_field(item, reasoning)
}

pub(crate) fn response_function_call_item(
    item_id: &str,
    status: &str,
    call_id: &str,
    name: &str,
    arguments: &str,
    reasoning: Option<&str>,
) -> Value {
    let mut item = json!({
        "id": item_id,
        "type": "function_call",
        "status": status,
        "call_id": call_id,
        "name": name,
        "arguments": arguments
    });
    attach_optional_reasoning_content_field(&mut item, reasoning);
    item
}

pub(crate) fn response_function_call_item_with_namespace(
    item_id: &str,
    status: &str,
    call_id: &str,
    name: &str,
    namespace: Option<&str>,
    arguments: &str,
    reasoning: Option<&str>,
) -> Value {
    let mut item =
        response_function_call_item(item_id, status, call_id, name, arguments, reasoning);
    if let Some(namespace) = namespace.filter(|value| !value.is_empty()) {
        if let Some(obj) = item.as_object_mut() {
            obj.insert("namespace".to_string(), json!(namespace));
        }
    }
    item
}

pub(crate) fn response_item_call_id(item: &Value) -> Option<String> {
    item.get("call_id")
        .or_else(|| item.get("id"))
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

pub(crate) fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(value) => value.trim().is_empty(),
        Value::Array(value) => value.is_empty(),
        Value::Object(value) => value.is_empty(),
        _ => false,
    }
}

pub(crate) fn split_leading_think_block(text: &str) -> Option<(String, String)> {
    let leading_ws_len = text.len() - text.trim_start().len();
    let after_ws = &text[leading_ws_len..];
    if !after_ws.starts_with(THINK_OPEN_TAG) {
        return None;
    }

    let body_start = leading_ws_len + THINK_OPEN_TAG.len();
    let close_relative = text[body_start..].find(THINK_CLOSE_TAG)?;
    let close_start = body_start + close_relative;
    let answer_start = close_start + THINK_CLOSE_TAG.len();

    Some((
        text[body_start..close_start].trim().to_string(),
        strip_think_answer_separator(&text[answer_start..]).to_string(),
    ))
}

fn strip_think_answer_separator(text: &str) -> &str {
    text.trim_start_matches(['\r', '\n', '\t', ' '])
}

enum ThinkPrefixDecision {
    NeedMore,
    Reasoning,
    Text,
}

fn leading_think_prefix_decision(buffer: &str) -> ThinkPrefixDecision {
    let trimmed = buffer.trim_start();
    if trimmed.is_empty() {
        return ThinkPrefixDecision::NeedMore;
    }

    if trimmed.starts_with(THINK_OPEN_TAG) {
        return ThinkPrefixDecision::Reasoning;
    }

    if THINK_OPEN_TAG.starts_with(trimmed) {
        return ThinkPrefixDecision::NeedMore;
    }

    ThinkPrefixDecision::Text
}

/// Length of the longest suffix of `text` that is a proper prefix of `</think>`.
/// Such a suffix starts with the ASCII `<`, so cutting there is always a char
/// boundary.
fn partial_think_close_tag_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    let tag = THINK_CLOSE_TAG.as_bytes();
    (1..tag.len())
        .rev()
        .find(|&len| bytes.ends_with(&tag[..len]))
        .unwrap_or(0)
}

/// A classified piece of streamed Chat `content`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ThinkPiece {
    Reasoning(String),
    Text(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum InlineThinkState {
    #[default]
    Detecting,
    Reasoning,
    AfterClose,
    Text,
}

/// Incrementally splits a leading `<think>...</think>` block out of streamed
/// Chat `content` deltas (MiniMax, or vLLM/Ollama without a reasoning parser).
///
/// Reasoning is emitted as soon as it arrives. Only a possible partial
/// `</think>` (at most 7 bytes) and trailing whitespace are held back, so the
/// concatenated reasoning equals the trimmed body [`split_leading_think_block`]
/// returns for the full text, and each delta is scanned once. The answer
/// separator after `</think>` is stripped even when it arrives in later deltas.
/// Content that does not open with `<think>` passes through unchanged once the
/// prefix is decided.
#[derive(Debug, Default)]
pub(crate) struct InlineThinkSplitter {
    state: InlineThinkState,
    /// Detecting: the undecided prefix. Reasoning: a possible partial close tag.
    buf: String,
    /// Reasoning whitespace held until more reasoning follows (dropped at close).
    held_ws: String,
    reasoning_started: bool,
}

impl InlineThinkSplitter {
    pub(crate) fn push(&mut self, delta: &str) -> Vec<ThinkPiece> {
        let mut pieces = Vec::new();
        match self.state {
            InlineThinkState::Detecting => {
                self.buf.push_str(delta);
                match leading_think_prefix_decision(&self.buf) {
                    ThinkPrefixDecision::NeedMore => {}
                    ThinkPrefixDecision::Text => {
                        self.state = InlineThinkState::Text;
                        pieces.push(ThinkPiece::Text(std::mem::take(&mut self.buf)));
                    }
                    ThinkPrefixDecision::Reasoning => {
                        self.state = InlineThinkState::Reasoning;
                        let buffered = std::mem::take(&mut self.buf);
                        let body_start =
                            buffered.len() - buffered.trim_start().len() + THINK_OPEN_TAG.len();
                        self.push_reasoning(&buffered[body_start..], &mut pieces);
                    }
                }
            }
            InlineThinkState::Reasoning => self.push_reasoning(delta, &mut pieces),
            InlineThinkState::AfterClose => self.push_after_close(delta, &mut pieces),
            InlineThinkState::Text => {
                if !delta.is_empty() {
                    pieces.push(ThinkPiece::Text(delta.to_string()));
                }
            }
        }
        pieces
    }

    /// Flushes held content at a boundary (tool calls, end of stream). An
    /// unclosed think block is emitted as reasoning; later content passes
    /// through as text.
    pub(crate) fn finish(&mut self) -> Vec<ThinkPiece> {
        let mut pieces = Vec::new();
        match self.state {
            InlineThinkState::Detecting => {
                let text = std::mem::take(&mut self.buf);
                if !text.is_empty() {
                    pieces.push(ThinkPiece::Text(text));
                }
            }
            InlineThinkState::Reasoning => {
                let rest = std::mem::take(&mut self.buf);
                self.emit_reasoning(&rest, &mut pieces);
                self.held_ws.clear();
            }
            InlineThinkState::AfterClose | InlineThinkState::Text => {}
        }
        self.state = InlineThinkState::Text;
        pieces
    }

    /// True until any content has been pushed.
    pub(crate) fn is_untouched(&self) -> bool {
        self.state == InlineThinkState::Detecting && self.buf.is_empty()
    }

    /// True when non-whitespace content is held back and not yet emitted.
    pub(crate) fn has_pending_content(&self) -> bool {
        !self.buf.trim().is_empty()
    }

    fn push_reasoning(&mut self, delta: &str, pieces: &mut Vec<ThinkPiece>) {
        self.buf.push_str(delta);
        if let Some(close) = self.buf.find(THINK_CLOSE_TAG) {
            let buffered = std::mem::take(&mut self.buf);
            self.emit_reasoning(&buffered[..close], pieces);
            self.held_ws.clear();
            self.state = InlineThinkState::AfterClose;
            self.push_after_close(&buffered[close + THINK_CLOSE_TAG.len()..], pieces);
            return;
        }

        let ready_len = self.buf.len() - partial_think_close_tag_len(&self.buf);
        if ready_len == 0 {
            return;
        }
        let partial_tag = self.buf.split_off(ready_len);
        let ready = std::mem::replace(&mut self.buf, partial_tag);
        self.emit_reasoning(&ready, pieces);
    }

    /// Emits reasoning text without the block's leading whitespace, holding
    /// trailing whitespace until more reasoning follows.
    fn emit_reasoning(&mut self, text: &str, pieces: &mut Vec<ThinkPiece>) {
        let core = text.trim_end();
        if core.is_empty() {
            if self.reasoning_started {
                self.held_ws.push_str(text);
            }
            return;
        }

        let mut out = std::mem::take(&mut self.held_ws);
        if self.reasoning_started {
            out.push_str(core);
        } else {
            out.push_str(core.trim_start());
            self.reasoning_started = true;
        }
        pieces.push(ThinkPiece::Reasoning(out));
        self.held_ws.push_str(&text[core.len()..]);
    }

    fn push_after_close(&mut self, delta: &str, pieces: &mut Vec<ThinkPiece>) {
        let answer = strip_think_answer_separator(delta);
        if !answer.is_empty() {
            self.state = InlineThinkState::Text;
            pieces.push(ThinkPiece::Text(answer.to_string()));
        }
    }
}

/// Text form of a Chat tool call's `function.arguments`.
///
/// Strings are the JSON text as sent. OpenAI-compatible relays (notably fake
/// streams wrapping a `chat.completion` message snapshot) may send the
/// arguments as a JSON object/array instead; those are serialized so the tool
/// never runs with empty input (C16). Any other value yields `None`.
pub(crate) fn chat_tool_arguments_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(_) | Value::Array(_) => serde_json::to_string(value).ok(),
        _ => None,
    }
}

/// Picks the tool slot for one entry of a Chat `tool_calls` delta, given the
/// slots already known as `(slot, call id)` pairs. An explicit `index` always
/// wins. Without one: an id already seen reuses its slot, and otherwise the
/// entry opens the next free slot, except that the first entry of a
/// `tool_calls` array (`position` 0) may continue `last_touched`: an id-less
/// entry extends it, a new id claims it if it only holds id-less arguments.
/// Later entries of the same array are always distinct calls. Shared by both
/// Chat stream converters so index-less relays are decoded the same way.
pub(crate) fn resolve_chat_tool_slot<'a, I>(
    known: I,
    index: Option<usize>,
    id: Option<&str>,
    position: usize,
    last_touched: Option<usize>,
) -> usize
where
    I: Iterator<Item = (usize, &'a str)> + Clone,
{
    if let Some(index) = index {
        return index;
    }
    let continued = last_touched.filter(|_| position == 0);
    let next_free_slot = || {
        known
            .clone()
            .map(|(slot, _)| slot)
            .max()
            .map_or(0, |max| max.saturating_add(1))
    };
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return continued.unwrap_or_else(next_free_slot);
    };
    if let Some((slot, _)) = known.clone().find(|(_, known_id)| *known_id == id) {
        return slot;
    }
    continued
        .filter(|&slot| {
            known
                .clone()
                .any(|(known_slot, known_id)| known_slot == slot && known_id.is_empty())
        })
        .unwrap_or_else(next_free_slot)
}

pub(crate) const CHAT_SSE_ERROR_FALLBACK_MESSAGE: &str = "upstream error event in SSE stream";

/// Detects an upstream error in a Chat Completions SSE chunk.
///
/// An `event: error` block always fails the stream; its message comes from
/// `chunk.error` or, when the data is the error object itself, from the chunk.
/// A plain data chunk only fails when `error` carries a reportable message:
/// one-api style gateways attach `"error": null` / `{}` / `{"message": ""}`
/// placeholders to every successful chunk, which must not abort the stream.
/// Returns the message and the error type (`type`, else `code`; numeric codes
/// are rendered as strings).
pub(crate) fn chat_sse_error(
    event_name: Option<&str>,
    chunk: &Value,
) -> Option<(String, Option<String>)> {
    let error = chunk.get("error").filter(|error| !error.is_null());

    if is_error_event(event_name) {
        let message = error
            .and_then(chat_error_message)
            .or_else(|| chat_error_message(chunk))
            .unwrap_or_else(|| CHAT_SSE_ERROR_FALLBACK_MESSAGE.to_string());
        let error_type = error
            .and_then(chat_error_type)
            .or_else(|| chat_error_type(chunk));
        return Some((message, error_type));
    }

    let error = error?;
    let message = chat_error_message(error)?;
    Some((message, chat_error_type(error)))
}

/// Longest prefix of `text` with at most `max_chars` characters.
pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> &str {
    text.char_indices()
        .nth(max_chars)
        .map_or(text, |(end, _)| &text[..end])
}

pub(crate) const ERROR_EXCERPT_MAX_CHARS: usize = 200;

fn is_error_event(event_name: Option<&str>) -> bool {
    event_name.is_some_and(|name| name.eq_ignore_ascii_case("error"))
}

/// Failure for a Chat SSE `data:` payload that is not JSON: only an
/// `event: error` block fails, with a bounded excerpt of the raw text as the
/// message (or the fallback when the payload is blank).
pub(crate) fn chat_sse_unparsed_error(
    event_name: Option<&str>,
    data: &str,
) -> Option<(String, Option<String>)> {
    if !is_error_event(event_name) {
        return None;
    }
    let excerpt = truncate_chars(data.trim(), ERROR_EXCERPT_MAX_CHARS);
    let message = if excerpt.is_empty() {
        CHAT_SSE_ERROR_FALLBACK_MESSAGE
    } else {
        excerpt
    };
    Some((message.to_string(), None))
}

/// [`chat_sse_error`], plus `finish_reason: "error"` on the first choice
/// counting as a failure even without a reportable `error` object (its type
/// or code is still used when present).
pub(crate) fn chat_sse_chunk_error(
    event_name: Option<&str>,
    chunk: &Value,
) -> Option<(String, Option<String>)> {
    if let Some(error) = chat_sse_error(event_name, chunk) {
        return Some(error);
    }

    let finish_reason = chunk
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str);
    (finish_reason == Some("error")).then(|| {
        (
            "Upstream stream finished with finish_reason=error".to_string(),
            chunk.get("error").and_then(chat_error_type),
        )
    })
}

/// Detects an upstream failure in one raw Chat SSE `data:` payload: an
/// `event: error` block (JSON or not), an `error` carrying a reportable
/// message (the `null`/`{}`/empty-message placeholders some gateways attach
/// to every chunk are ignored) or `finish_reason: "error"`. Returns the
/// message and the upstream error type or code.
pub(crate) fn chat_sse_payload_error(
    event_name: Option<&str>,
    data: &str,
) -> Option<(String, Option<String>)> {
    // `"error"` also matches `"finish_reason":"error"`, so ordinary chunks skip parsing.
    if !is_error_event(event_name) && !data.contains("\"error\"") {
        return None;
    }
    match serde_json::from_str::<Value>(data) {
        Ok(chunk) => chat_sse_chunk_error(event_name, &chunk),
        Err(_) => chat_sse_unparsed_error(event_name, data),
    }
}

/// Non-streaming counterpart of [`chat_sse_payload_error`]: a Chat Completions
/// response body (including one aggregated from an unlabeled SSE stream)
/// fails when it carries a reportable `error` (the `null` / `{}` /
/// empty-message / code-only placeholders are ignored exactly as for streams)
/// or when its first choice finished with `finish_reason: "error"`.
/// Returns the message and the upstream error type or code.
pub(crate) fn chat_completion_error(body: &Value) -> Option<(String, Option<String>)> {
    if let Some(error) = chat_sse_error(None, body) {
        return Some(error);
    }

    let finish_reason = body
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str);
    (finish_reason == Some("error")).then(|| {
        (
            "Upstream Chat Completions response finished with finish_reason=error".to_string(),
            body.get("error").and_then(chat_error_type),
        )
    })
}

/// [`chat_completion_error`] as the error the non-streaming Chat converters
/// return instead of turning the failure into a successful reply.
pub(crate) fn chat_completion_failure(body: &Value) -> Option<ProxyError> {
    let (message, error_type) = chat_completion_error(body)?;
    let error_type = error_type
        .map(|error_type| format!(" ({error_type})"))
        .unwrap_or_default();
    Some(ProxyError::TransformError(format!(
        "Upstream Chat Completions response failed: {message}{error_type}"
    )))
}

fn chat_error_message(error: &Value) -> Option<String> {
    if let Some(text) = error.as_str() {
        return (!text.is_empty()).then(|| text.to_string());
    }
    ["message", "detail"].into_iter().find_map(|key| {
        error
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(ToString::to_string)
    })
}

pub(crate) fn chat_error_type(error: &Value) -> Option<String> {
    ["type", "code"]
        .into_iter()
        .find_map(|key| match error.get(key)? {
            Value::String(text) if !text.is_empty() => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `error` values one-api style gateways attach to successful responses;
    /// `None` means no `error` key at all.
    fn error_placeholders() -> [Option<Value>; 7] {
        [
            Some(Value::Null),
            Some(json!({})),
            Some(json!({"message": ""})),
            Some(json!({"code": 500})),
            Some(json!("")),
            Some(json!(false)),
            None,
        ]
    }

    fn with_error_placeholder(mut body: Value, placeholder: Option<Value>) -> Value {
        if let Some(placeholder) = placeholder {
            body["error"] = placeholder;
        }
        body
    }

    #[test]
    fn chat_sse_error_ignores_placeholders() {
        for placeholder in error_placeholders() {
            let chunk = with_error_placeholder(json!({"id": "c1", "choices": []}), placeholder);
            assert_eq!(chat_sse_error(None, &chunk), None, "{chunk}");
            assert_eq!(chat_sse_error(Some("message"), &chunk), None, "{chunk}");
        }
    }

    #[test]
    fn chat_completion_error_detects_finish_reason_error() {
        let finish_reason_error =
            "Upstream Chat Completions response finished with finish_reason=error";
        assert_eq!(
            chat_completion_error(&json!({
                "choices": [{"message": {"content": "Partial"}, "finish_reason": "error"}]
            })),
            Some((finish_reason_error.to_string(), None))
        );
        assert_eq!(
            chat_completion_error(&json!({
                "error": {"code": 500},
                "choices": [{"message": {"content": "Partial"}, "finish_reason": "error"}]
            })),
            Some((finish_reason_error.to_string(), Some("500".to_string())))
        );
        for finish_reason in ["stop", "length", "content_filter", "tool_calls"] {
            let body = json!({
                "choices": [{"message": {"content": "ok"}, "finish_reason": finish_reason}]
            });
            assert_eq!(chat_completion_error(&body), None, "{body}");
        }
    }

    #[test]
    fn chat_completion_error_reports_error_envelope_message_and_type() {
        let error = json!({"message": "quota exceeded", "type": "rate_limit_error"});
        let expected = Some((
            "quota exceeded".to_string(),
            Some("rate_limit_error".to_string()),
        ));
        assert_eq!(
            chat_completion_error(&json!({"error": error, "choices": []})),
            expected
        );
        assert_eq!(chat_completion_error(&json!({ "error": error })), expected);
        // A reportable error wins over finish_reason=error.
        assert_eq!(
            chat_completion_error(&json!({
                "error": error,
                "choices": [{"message": {"content": ""}, "finish_reason": "error"}]
            })),
            expected
        );
    }

    #[test]
    fn chat_completion_error_ignores_placeholders() {
        for placeholder in error_placeholders() {
            let body = with_error_placeholder(
                json!({"choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}]}),
                placeholder,
            );
            assert_eq!(chat_completion_error(&body), None, "{body}");
            assert!(chat_completion_failure(&body).is_none(), "{body}");
        }
    }

    #[test]
    fn chat_completion_failure_formats_message_and_type() {
        let failure = chat_completion_failure(&json!({
            "error": {"message": "quota exceeded", "type": "rate_limit_error"}
        }));
        assert!(
            matches!(
                &failure,
                Some(ProxyError::TransformError(message))
                    if message == "Upstream Chat Completions response failed: quota exceeded (rate_limit_error)"
            ),
            "{failure:?}"
        );
    }

    #[test]
    fn resolve_chat_tool_slot_table() {
        fn resolve(
            known: &[(usize, &str)],
            index: Option<usize>,
            id: Option<&str>,
            position: usize,
            last_touched: Option<usize>,
        ) -> usize {
            resolve_chat_tool_slot(known.iter().copied(), index, id, position, last_touched)
        }

        assert_eq!(resolve(&[], Some(3), Some("x"), 0, Some(1)), 3);
        assert_eq!(resolve(&[], None, Some("x"), 2, None), 0);
        assert_eq!(resolve(&[], None, None, 0, None), 0);
        assert_eq!(resolve(&[], None, Some(""), 1, None), 0);

        let slots = [(0, "call_a"), (4, "call_b")];
        assert_eq!(resolve(&slots, None, Some("call_b"), 0, Some(0)), 4);
        assert_eq!(resolve(&slots, None, Some("call_b"), 1, Some(0)), 4);
        assert_eq!(resolve(&slots, None, Some("call_c"), 0, Some(4)), 5);
        assert_eq!(resolve(&slots, None, None, 0, Some(4)), 4);
        // Later entries of one tool_calls array are distinct calls, never
        // continuations of the last touched slot.
        assert_eq!(resolve(&slots, None, None, 1, Some(4)), 5);
        assert_eq!(resolve(&slots, None, None, 1, None), 5);

        let id_less = [(0, "")];
        assert_eq!(resolve(&id_less, None, Some("call_a"), 0, Some(0)), 0);
        assert_eq!(resolve(&id_less, None, Some("call_a"), 0, None), 1);
        assert_eq!(resolve(&id_less, None, Some("call_a"), 1, Some(0)), 1);

        let huge = [(usize::MAX, "call_a")];
        assert_eq!(resolve(&huge, None, Some("call_b"), 0, None), usize::MAX);
    }

    #[test]
    fn chat_tool_arguments_text_accepts_string_and_structured_forms() {
        assert_eq!(
            chat_tool_arguments_text(&json!("{\"city\":")),
            Some("{\"city\":".to_string())
        );
        assert_eq!(chat_tool_arguments_text(&json!("")), Some(String::new()));
        assert_eq!(
            chat_tool_arguments_text(&json!({"city": "SF"})),
            Some("{\"city\":\"SF\"}".to_string())
        );
        assert_eq!(
            chat_tool_arguments_text(&json!([1, 2])),
            Some("[1,2]".to_string())
        );
        for other in [json!(null), json!(1), json!(true)] {
            assert_eq!(chat_tool_arguments_text(&other), None, "{other}");
        }
    }

    #[test]
    fn chat_sse_error_extracts_message_and_type() {
        assert_eq!(
            chat_sse_error(
                None,
                &json!({"error": {"message": "quota exceeded", "code": "rate_limit_exceeded"}})
            ),
            Some((
                "quota exceeded".to_string(),
                Some("rate_limit_exceeded".to_string())
            ))
        );
        assert_eq!(
            chat_sse_error(
                None,
                &json!({"error": {"message": "bad request", "type": "invalid_request_error", "code": "x"}})
            ),
            Some((
                "bad request".to_string(),
                Some("invalid_request_error".to_string())
            ))
        );
        assert_eq!(
            chat_sse_error(None, &json!({"error": "upstream exploded"})),
            Some(("upstream exploded".to_string(), None))
        );
        assert_eq!(
            chat_sse_error(
                None,
                &json!({"error": {"detail": "not allowed", "code": 403}})
            ),
            Some(("not allowed".to_string(), Some("403".to_string())))
        );
        assert_eq!(
            chat_sse_error(
                None,
                &json!({"error": {"message": "", "detail": "fallback"}})
            ),
            Some(("fallback".to_string(), None))
        );
    }

    #[test]
    fn chat_sse_error_named_event_always_fails() {
        assert_eq!(
            chat_sse_error(
                Some("error"),
                &json!({"message": "insufficient_user_quota", "code": 429})
            ),
            Some((
                "insufficient_user_quota".to_string(),
                Some("429".to_string())
            ))
        );
        assert_eq!(
            chat_sse_error(
                Some("ERROR"),
                &json!({"error": {"message": "bad request", "type": "invalid_request_error"}})
            ),
            Some((
                "bad request".to_string(),
                Some("invalid_request_error".to_string())
            ))
        );
        assert_eq!(
            chat_sse_error(Some("error"), &json!({"error": null})),
            Some((CHAT_SSE_ERROR_FALLBACK_MESSAGE.to_string(), None))
        );
        assert_eq!(
            chat_sse_error(Some("error"), &json!({"error": {}, "detail": "denied"})),
            Some(("denied".to_string(), None))
        );
    }

    #[test]
    fn chat_sse_payload_error_covers_non_json_events_and_finish_reason_error() {
        assert_eq!(
            chat_sse_payload_error(Some("error"), "quota exceeded"),
            Some(("quota exceeded".to_string(), None))
        );
        assert_eq!(
            chat_sse_payload_error(Some("error"), "   "),
            Some((CHAT_SSE_ERROR_FALLBACK_MESSAGE.to_string(), None))
        );
        let long = format!("timeout {}", "é".repeat(300));
        let (message, _) = chat_sse_payload_error(Some("error"), &long).unwrap();
        assert_eq!(message.chars().count(), ERROR_EXCERPT_MAX_CHARS);
        assert_eq!(chat_sse_payload_error(None, "not json \"error\""), None);

        assert_eq!(
            chat_sse_payload_error(
                None,
                r#"{"choices":[{"delta":{},"finish_reason":"error"}]}"#
            ),
            Some((
                "Upstream stream finished with finish_reason=error".to_string(),
                None
            ))
        );
        assert_eq!(
            chat_sse_payload_error(
                None,
                r#"{"error":{"code":500},"choices":[{"delta":{"content":""},"finish_reason":"error"}]}"#
            ),
            Some((
                "Upstream stream finished with finish_reason=error".to_string(),
                Some("500".to_string())
            ))
        );
        assert_eq!(
            chat_sse_payload_error(
                None,
                r#"{"error":{"code":429,"message":"slow down"},"choices":[{"delta":{},"finish_reason":"error"}]}"#
            ),
            Some(("slow down".to_string(), Some("429".to_string())))
        );
    }

    #[test]
    fn chat_sse_payload_error_ignores_ordinary_chunks_and_placeholders() {
        for data in [
            r#"{"choices":[{"delta":{"content":"hi"}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            r#"{"error":null,"choices":[{"delta":{"content":"hi"}}]}"#,
            r#"{"error":{},"choices":[{"delta":{"content":"hi"}}]}"#,
            r#"{"error":{"message":""},"choices":[{"delta":{"content":"hi"}}]}"#,
            r#"{"error":{"code":500},"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
        ] {
            assert_eq!(chat_sse_payload_error(None, data), None, "{data}");
        }
    }

    #[test]
    fn extract_reasoning_from_fields_matches_field_text() {
        let cases = [
            (json!({}), None),
            (json!({"reasoning_content": "rc"}), Some("rc")),
            (json!({"reasoning": "r"}), Some("r")),
            (
                json!({"reasoning": null, "reasoning_content": "rc"}),
                Some("rc"),
            ),
            (
                json!({"reasoning": "r", "reasoning_content": "rc"}),
                Some("rc"),
            ),
            (
                json!({"reasoning": "r", "reasoning_content": ""}),
                Some("r"),
            ),
            (json!({"reasoning_content": ""}), None),
            (json!({"reasoning": {"content": "c"}}), Some("c")),
            (json!({"reasoning": {"text": "t"}}), Some("t")),
            (json!({"reasoning": {"summary": "s"}}), Some("s")),
            (json!({"reasoning": {"content": ""}}), None),
            (
                json!({"reasoning_details": [{"text": "d1"}, {"text": "d2"}]}),
                Some("d1\n\nd2"),
            ),
            (json!({"reasoning_details": {"summary": "ds"}}), Some("ds")),
            (json!({"reasoning_details": "dstr"}), Some("dstr")),
            (
                json!({"reasoning": {"content": "c"}, "reasoning_details": [{"text": "d"}]}),
                Some("c"),
            ),
            (json!({"reasoning": 5, "reasoning_details": []}), None),
        ];

        for (value, expected) in cases {
            let from_fields = extract_reasoning_from_fields(
                value.get("reasoning_content"),
                value.get("reasoning"),
                value.get("reasoning_details"),
            );
            assert_eq!(from_fields.as_deref(), expected, "{value}");
            assert_eq!(extract_reasoning_field_text(&value), from_fields, "{value}");
        }
    }

    fn reasoning(text: &str) -> ThinkPiece {
        ThinkPiece::Reasoning(text.to_string())
    }

    fn text(text: &str) -> ThinkPiece {
        ThinkPiece::Text(text.to_string())
    }

    /// Feeds `deltas`, then `finish()`, returning (reasoning, text) concatenations.
    fn split_streamed(deltas: &[&str]) -> (String, String) {
        let mut splitter = InlineThinkSplitter::default();
        let mut pieces = Vec::new();
        for delta in deltas {
            pieces.extend(splitter.push(delta));
        }
        pieces.extend(splitter.finish());

        let mut reasoning = String::new();
        let mut text = String::new();
        for piece in pieces {
            match piece {
                ThinkPiece::Reasoning(value) => {
                    assert!(!value.is_empty(), "empty reasoning piece for {deltas:?}");
                    reasoning.push_str(&value);
                }
                ThinkPiece::Text(value) => {
                    assert!(!value.is_empty(), "empty text piece for {deltas:?}");
                    text.push_str(&value);
                }
            }
        }
        (reasoning, text)
    }

    fn char_boundaries(input: &str) -> Vec<usize> {
        (0..=input.len())
            .filter(|&offset| input.is_char_boundary(offset))
            .collect()
    }

    #[test]
    fn splitter_streams_reasoning_before_close() {
        let mut splitter = InlineThinkSplitter::default();

        assert_eq!(splitter.push("<thi"), vec![]);
        assert_eq!(splitter.push("nk>\nAB"), vec![reasoning("AB")]);
        assert_eq!(splitter.push("C</th"), vec![reasoning("C")]);
        assert_eq!(splitter.push("ink>\n\nanswer"), vec![text("answer")]);
        assert_eq!(splitter.push(" more"), vec![text(" more")]);
        assert_eq!(splitter.finish(), vec![]);
    }

    #[test]
    fn splitter_close_tag_split_at_every_offset() {
        let inputs = [
            "<think>\n  Need context.\n plan  \n</think>\n\n answer",
            "  <think>推理过程</think>答案",
            "<think></think>\r\n\tok",
            "<think> a <b> </thi c < /think </think>x",
            "<think>x <</think>",
            "<think>a</think></think>tail",
            "<think>\u{3000}全角空白\u{3000}</think>\n结果",
        ];

        for input in inputs {
            let expected = split_leading_think_block(input).expect(input);
            let boundaries = char_boundaries(input);
            for &first in &boundaries {
                for &second in boundaries.iter().filter(|&&offset| offset >= first) {
                    let deltas = [&input[..first], &input[first..second], &input[second..]];
                    assert_eq!(
                        split_streamed(&deltas),
                        expected,
                        "input {input:?} split as {deltas:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn splitter_multibyte_adjacent_to_tag() {
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(splitter.push("<think>思考"), vec![reasoning("思考")]);
        assert_eq!(splitter.push("中文</"), vec![reasoning("中文")]);
        assert_eq!(splitter.push("think>回答"), vec![text("回答")]);

        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(splitter.push("<think>中文<"), vec![reasoning("中文")]);
        assert_eq!(splitter.push("思"), vec![reasoning("<思")]);
        assert_eq!(splitter.push("</think>"), vec![]);
        assert_eq!(splitter.push("答"), vec![text("答")]);

        let input = "<think>思考中文</think>回答";
        for offset in char_boundaries(input) {
            assert_eq!(
                split_streamed(&[&input[..offset], &input[offset..]]),
                ("思考中文".to_string(), "回答".to_string())
            );
        }
    }

    #[test]
    fn splitter_strips_separator_across_deltas() {
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(splitter.push("<think>x</think>"), vec![reasoning("x")]);
        assert_eq!(splitter.push("\n"), vec![]);
        assert_eq!(splitter.push("\r\n\t "), vec![]);
        assert_eq!(splitter.push("answer"), vec![text("answer")]);
        assert_eq!(splitter.push("\n\nnext"), vec![text("\n\nnext")]);
    }

    #[test]
    fn splitter_non_think_text_passthrough() {
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(splitter.push("<thi"), vec![]);
        assert_eq!(splitter.push("s is text"), vec![text("<this is text")]);
        assert_eq!(
            splitter.push(" <think>x</think>"),
            vec![text(" <think>x</think>")]
        );
        assert_eq!(splitter.finish(), vec![]);

        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(splitter.push("Hello"), vec![text("Hello")]);

        for input in [
            "plain answer",
            " <thx",
            "\n\n<thinking>no</thinking>",
            "答案",
        ] {
            for offset in char_boundaries(input) {
                assert_eq!(
                    split_streamed(&[&input[..offset], &input[offset..]]),
                    (String::new(), input.to_string())
                );
            }
        }

        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(splitter.push("<th"), vec![]);
        assert!(splitter.has_pending_content());
        assert_eq!(splitter.finish(), vec![text("<th")]);
        assert_eq!(splitter.push("after"), vec![text("after")]);
    }

    #[test]
    fn splitter_unclosed_think_flushes_as_reasoning_on_finish() {
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(
            splitter.push("<think> thinking  "),
            vec![reasoning("thinking")]
        );
        assert_eq!(splitter.push("more </thi"), vec![reasoning("  more")]);
        assert!(splitter.has_pending_content());
        assert_eq!(splitter.finish(), vec![reasoning(" </thi")]);
        assert_eq!(splitter.push("tail"), vec![text("tail")]);

        assert_eq!(
            split_streamed(&["<think>\nabc  ", " \n"]),
            ("abc".to_string(), String::new())
        );
        assert_eq!(
            split_streamed(&["<think>", "  "]),
            (String::new(), String::new())
        );
    }
}

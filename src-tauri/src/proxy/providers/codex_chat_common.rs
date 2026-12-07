use serde_json::{json, Map, Value};

const THINK_OPEN_TAG: &str = "<think>";
const THINK_CLOSE_TAG: &str = "</think>";

// 穷举上游可能的 reasoning 回传字段，优先级：reasoning_content > reasoning(字符串/对象) > reasoning_details。
// 不依赖 provider meta 的 outputFormat 声明，因此对各家 Chat 兼容接口都能兜底提取。
pub(crate) fn extract_reasoning_field_text(value: &Value) -> Option<String> {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(reasoning) = value.get("reasoning") {
        for key in ["content", "text", "summary"] {
            if let Some(text) = reasoning.get(key).and_then(|v| v.as_str()) {
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }

    if let Some(details) = value.get("reasoning_details") {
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

/// Whether a Chat Completions chunk's top-level `error` value reports a real
/// failure.
///
/// Some OpenAI-compatible gateways attach a placeholder `error` to every chunk
/// of a successful stream (`null`, `false`, `""`, `{}`, `{"message":""}`,
/// `{"code":0}`). Only a non-empty string, or an object with a non-empty
/// `message`/`detail`, a non-empty string `type`, or a non-zero `code`, counts.
/// Shared by the streaming converter and the non-stream SSE aggregator so both
/// paths fail on the same shapes.
pub(crate) fn chat_error_is_reportable(error: &Value) -> bool {
    match error {
        Value::String(text) => !text.trim().is_empty(),
        Value::Object(fields) => {
            let non_empty_text = |key: &str| {
                fields
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|text| !text.trim().is_empty())
            };
            let meaningful_code = match fields.get("code") {
                Some(Value::String(code)) => !code.trim().is_empty() && code.trim() != "0",
                Some(Value::Number(code)) => code.as_f64() != Some(0.0),
                _ => false,
            };
            non_empty_text("message")
                || non_empty_text("detail")
                || non_empty_text("type")
                || meaningful_code
        }
        _ => false,
    }
}

/// Human-readable text of a Chat error value: `message`, then `detail`, then
/// the value itself when it is a string. Blank text counts as absent.
pub(crate) fn chat_error_text(error: &Value) -> Option<String> {
    error
        .get("message")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            error
                .get("detail")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
        })
        .or_else(|| error.as_str().filter(|text| !text.trim().is_empty()))
        .map(ToString::to_string)
}

/// Detect an in-band error carried by one Chat Completions SSE payload.
///
/// An error is signalled by an `event: error` SSE block, a reportable
/// top-level `error` (see [`chat_error_is_reportable`]; placeholder shapes
/// such as `null`, `{}` or `false` that some gateways attach to every chunk
/// are ignored), or OpenRouter's `choices[0].finish_reason == "error"`.
///
/// Returns the error source (the reportable `error` value, else the payload
/// itself) and its message: [`chat_error_text`] of the source, else a fixed
/// finish_reason message, else the source as compact JSON. Shared by the
/// Claude (Anthropic SSE) and Codex (Responses SSE) Chat converters, which map
/// the source to their own error types, so both fail on the same shapes.
pub(crate) fn chat_stream_error_signal<'a>(
    event_name: Option<&str>,
    value: &'a Value,
) -> Option<(&'a Value, String)> {
    let error = value
        .get("error")
        .filter(|error| chat_error_is_reportable(error));
    let finish_error = value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        == Some("error");
    if event_name != Some("error") && error.is_none() && !finish_error {
        return None;
    }

    let source = error.unwrap_or(value);
    let message = chat_error_text(source).unwrap_or_else(|| {
        if error.is_none() && finish_error {
            "Upstream stream finished with finish_reason \"error\"".to_string()
        } else {
            serde_json::to_string(source).unwrap_or_default()
        }
    });
    Some((source, message))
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

pub(crate) fn strip_leading_think_open_tag(text: &str) -> Option<String> {
    let leading_ws_len = text.len() - text.trim_start().len();
    let after_ws = &text[leading_ws_len..];
    after_ws
        .strip_prefix(THINK_OPEN_TAG)
        .map(|value| value.trim().to_string())
}

fn strip_think_answer_separator(text: &str) -> &str {
    text.trim_start_matches(['\r', '\n', '\t', ' '])
}

/// One piece of Chat `content` classified by [`InlineThinkSplitter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ThinkSegment {
    Reasoning(String),
    Text(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum InlineThinkPhase {
    /// No non-whitespace content yet: buffering whitespace and any partial `<think>`.
    #[default]
    Detecting,
    /// Inside `<think>`: the buffer holds trailing whitespace and any partial
    /// `</think>` that must not be emitted yet.
    Reasoning,
    /// After `</think>`: dropping the answer separator (`\r\n\t `).
    AfterClose,
    /// Plain passthrough.
    Text,
}

/// Incremental, protocol-agnostic splitter for a leading inline
/// `<think>…</think>` block in streamed Chat `content`.
///
/// The concatenated output matches [`split_leading_think_block`] (or, for an
/// unterminated think, [`strip_leading_think_open_tag`]) on the whole text:
/// - It activates only when the first non-whitespace content starts with
///   `<think>`; content that does not is passed through byte-identical,
///   leading whitespace included.
/// - Reasoning is trimmed exactly as `.trim()` would trim it: whitespace after
///   `<think>` is dropped, and trailing whitespace is held back together with
///   any suffix that could start `</think>`, so reasoning still streams
///   incrementally before the close tag arrives.
/// - `\r\n\t ` right after `</think>` is stripped.
/// - [`finish`](Self::finish) flushes an unterminated think as reasoning
///   (end-trimmed) and an undecided buffer as text.
#[derive(Debug, Default)]
pub(crate) struct InlineThinkSplitter {
    phase: InlineThinkPhase,
    buffer: String,
    /// A non-empty reasoning segment has been emitted.
    reasoning_started: bool,
}

impl InlineThinkSplitter {
    /// Pass all further content through as text. Only takes effect before any
    /// content was seen, e.g. because the upstream already sends a reasoning
    /// field and a literal leading `<think>` must not be reinterpreted.
    pub(crate) fn disable_if_undecided(&mut self) {
        if self.phase == InlineThinkPhase::Detecting && self.buffer.is_empty() {
            self.phase = InlineThinkPhase::Text;
        }
    }

    /// Feed the next content delta.
    pub(crate) fn push(&mut self, chunk: &str) -> Vec<ThinkSegment> {
        let mut out = Vec::new();
        if chunk.is_empty() {
            return out;
        }
        match self.phase {
            InlineThinkPhase::Text => out.push(ThinkSegment::Text(chunk.to_string())),
            InlineThinkPhase::AfterClose => self.push_after_close(chunk, &mut out),
            InlineThinkPhase::Reasoning => self.push_reasoning(chunk, &mut out),
            InlineThinkPhase::Detecting => {
                self.buffer.push_str(chunk);
                let trimmed = self.buffer.trim_start();
                if trimmed.is_empty() {
                    return out;
                }
                if let Some(body) = trimmed.strip_prefix(THINK_OPEN_TAG) {
                    let body = body.to_string();
                    self.buffer.clear();
                    self.phase = InlineThinkPhase::Reasoning;
                    self.push_reasoning(&body, &mut out);
                } else if !THINK_OPEN_TAG.starts_with(trimmed) {
                    self.phase = InlineThinkPhase::Text;
                    out.push(ThinkSegment::Text(std::mem::take(&mut self.buffer)));
                }
            }
        }
        out
    }

    /// Flush everything still held back. Further content passes through as text.
    pub(crate) fn finish(&mut self) -> Vec<ThinkSegment> {
        let buffer = std::mem::take(&mut self.buffer);
        let phase = std::mem::replace(&mut self.phase, InlineThinkPhase::Text);
        match phase {
            InlineThinkPhase::Detecting if !buffer.is_empty() => vec![ThinkSegment::Text(buffer)],
            InlineThinkPhase::Reasoning => {
                // Leading whitespace was already dropped while buffering.
                let reasoning = buffer.trim_end();
                if reasoning.is_empty() {
                    Vec::new()
                } else {
                    self.reasoning_started = true;
                    vec![ThinkSegment::Reasoning(reasoning.to_string())]
                }
            }
            _ => Vec::new(),
        }
    }

    fn push_reasoning(&mut self, chunk: &str, out: &mut Vec<ThinkSegment>) {
        self.buffer.push_str(chunk);
        if !self.reasoning_started {
            // Whitespace at the start of the reasoning is trimmed like `.trim()`.
            let leading_ws = self.buffer.len() - self.buffer.trim_start().len();
            self.buffer.drain(..leading_ws);
        }

        if let Some(close) = self.buffer.find(THINK_CLOSE_TAG) {
            let reasoning = self.buffer[..close].trim_end();
            if !reasoning.is_empty() {
                out.push(ThinkSegment::Reasoning(reasoning.to_string()));
                self.reasoning_started = true;
            }
            let rest = self.buffer[close + THINK_CLOSE_TAG.len()..].to_string();
            self.buffer.clear();
            self.phase = InlineThinkPhase::AfterClose;
            self.push_after_close(&rest, out);
            return;
        }

        // Hold back a possible partial `</think>` and the whitespace before it.
        let partial_close = (1..THINK_CLOSE_TAG.len())
            .rev()
            .find(|len| self.buffer.ends_with(&THINK_CLOSE_TAG[..*len]))
            .unwrap_or(0);
        let safe_len = self.buffer[..self.buffer.len() - partial_close]
            .trim_end()
            .len();
        if safe_len > 0 {
            let reasoning: String = self.buffer.drain(..safe_len).collect();
            out.push(ThinkSegment::Reasoning(reasoning));
            self.reasoning_started = true;
        }
    }

    fn push_after_close(&mut self, chunk: &str, out: &mut Vec<ThinkSegment>) {
        let answer = strip_think_answer_separator(chunk);
        if !answer.is_empty() {
            self.phase = InlineThinkPhase::Text;
            out.push(ThinkSegment::Text(answer.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_error_reportability_ignores_placeholders() {
        for placeholder in [
            json!(null),
            json!(false),
            json!(true),
            json!(0),
            json!(""),
            json!("  "),
            json!([]),
            json!({}),
            json!({"message": ""}),
            json!({"message": " ", "detail": ""}),
            json!({"message": null, "code": null, "type": ""}),
            json!({"code": 0}),
            json!({"code": "0"}),
            json!({"code": ""}),
        ] {
            assert!(
                !chat_error_is_reportable(&placeholder),
                "{placeholder} must be a placeholder"
            );
        }
        for real in [
            json!("upstream failed"),
            json!({"message": "Rate limit exceeded"}),
            json!({"detail": "bad gateway"}),
            json!({"code": 429}),
            json!({"code": "server_error"}),
            json!({"type": "overloaded_error"}),
            json!({"message": "", "code": 500}),
        ] {
            assert!(chat_error_is_reportable(&real), "{real} must be reportable");
        }
    }

    #[test]
    fn chat_error_text_prefers_message_then_detail_then_string() {
        assert_eq!(
            chat_error_text(&json!({"message": "m", "detail": "d"})).as_deref(),
            Some("m")
        );
        assert_eq!(
            chat_error_text(&json!({"message": "", "detail": "d"})).as_deref(),
            Some("d")
        );
        assert_eq!(chat_error_text(&json!("plain")).as_deref(), Some("plain"));
        assert_eq!(chat_error_text(&json!({"code": 429})), None);
    }

    #[test]
    fn chat_stream_error_signal_cases() {
        // No signal: a normal chunk, and placeholder `error` fields.
        let normal = json!({"choices": [{"delta": {"content": "hi"}}]});
        assert!(chat_stream_error_signal(None, &normal).is_none());
        for placeholder in [
            json!(null),
            json!({}),
            json!(false),
            json!({"message": ""}),
            json!({"code": 0}),
        ] {
            let chunk = json!({"error": placeholder, "choices": [{"delta": {"content": "hi"}}]});
            assert!(
                chat_stream_error_signal(None, &chunk).is_none(),
                "{chunk} must not signal an error"
            );
        }

        // A reportable error: the source is the `error` value.
        let chunk = json!({"error": {"message": "quota", "code": 429}});
        let (source, message) = chat_stream_error_signal(None, &chunk).unwrap();
        assert_eq!(source, &json!({"message": "quota", "code": 429}));
        assert_eq!(message, "quota");

        // A code-only error falls back to the compact JSON of the source.
        let chunk = json!({"error": {"code": 429}});
        let (source, message) = chat_stream_error_signal(None, &chunk).unwrap();
        assert_eq!(source, &json!({"code": 429}));
        assert_eq!(message, "{\"code\":429}");

        // A string error is its own message.
        let chunk = json!({"error": "upstream failed"});
        let (_, message) = chat_stream_error_signal(None, &chunk).unwrap();
        assert_eq!(message, "upstream failed");

        // finish_reason "error" with a placeholder error: the source is the chunk.
        let chunk = json!({"error": {}, "choices": [{"delta": {}, "finish_reason": "error"}]});
        let (source, message) = chat_stream_error_signal(None, &chunk).unwrap();
        assert_eq!(source, &chunk);
        assert_eq!(
            message,
            "Upstream stream finished with finish_reason \"error\""
        );

        // `event: error` always signals, even with a placeholder payload.
        let chunk = json!({"error": {}});
        let (source, message) = chat_stream_error_signal(Some("error"), &chunk).unwrap();
        assert_eq!(source, &chunk);
        assert_eq!(message, "{\"error\":{}}");
        let chunk = json!({"message": "bad request"});
        let (_, message) = chat_stream_error_signal(Some("error"), &chunk).unwrap();
        assert_eq!(message, "bad request");
        assert!(chat_stream_error_signal(Some("message"), &normal).is_none());
    }

    /// Concatenate the splitter output into `(reasoning, text)` and check that
    /// no segment is empty.
    fn join_segments(segments: &[ThinkSegment]) -> (String, String) {
        let mut reasoning = String::new();
        let mut text = String::new();
        for segment in segments {
            match segment {
                ThinkSegment::Reasoning(part) => {
                    assert!(!part.is_empty(), "empty reasoning segment");
                    reasoning.push_str(part);
                }
                ThinkSegment::Text(part) => {
                    assert!(!part.is_empty(), "empty text segment");
                    text.push_str(part);
                }
            }
        }
        (reasoning, text)
    }

    fn split_chunks(chunks: &[&str]) -> Vec<ThinkSegment> {
        let mut splitter = InlineThinkSplitter::default();
        let mut segments = Vec::new();
        for chunk in chunks {
            segments.extend(splitter.push(chunk));
        }
        segments.extend(splitter.finish());
        segments
    }

    /// Expected `(reasoning, text)` for the whole content, from the
    /// non-streaming helpers.
    fn expected_split(text: &str) -> (String, String) {
        if let Some(split) = split_leading_think_block(text) {
            split
        } else if let Some(reasoning) = strip_leading_think_open_tag(text) {
            (reasoning, String::new())
        } else {
            (String::new(), text.to_string())
        }
    }

    /// Every way to cut `text` into 1, 2 or 3 chunks at char boundaries.
    fn all_chunkings(text: &str) -> Vec<Vec<&str>> {
        let bounds: Vec<usize> = (0..=text.len())
            .filter(|i| text.is_char_boundary(*i))
            .collect();
        let mut out = vec![vec![text]];
        for &i in &bounds {
            out.push(vec![&text[..i], &text[i..]]);
            for &j in bounds.iter().filter(|j| **j >= i) {
                out.push(vec![&text[..i], &text[i..j], &text[j..]]);
            }
        }
        out
    }

    #[test]
    fn splitter_handles_tag_split_across_chunks() {
        let text = "<think>a</think>b";
        for chunks in all_chunkings(text) {
            let segments = split_chunks(&chunks);
            assert_eq!(
                join_segments(&segments),
                ("a".to_string(), "b".to_string()),
                "chunks: {chunks:?}"
            );
            for segment in &segments {
                let (ThinkSegment::Reasoning(part) | ThinkSegment::Text(part)) = segment;
                assert!(
                    !part.contains('<') && !part.contains('>'),
                    "tag leaked: {chunks:?}"
                );
            }
        }
    }

    #[test]
    fn splitter_passthrough_without_leading_tag() {
        for text in [
            "Hello <think>x</think>",
            "  \n Hello",
            "<b>bold</b>",
            "<thinking>no</thinking>",
            "<",
            "  <thi",
            "\n\n",
            "答案 <think>",
        ] {
            for chunks in all_chunkings(text) {
                let segments = split_chunks(&chunks);
                assert!(
                    segments
                        .iter()
                        .all(|segment| matches!(segment, ThinkSegment::Text(_))),
                    "{text:?} {chunks:?}"
                );
                assert_eq!(join_segments(&segments).1, text, "{chunks:?}");
            }
        }

        // Once decided, text is forwarded immediately and byte-identical.
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(
            splitter.push(" Hi"),
            vec![ThinkSegment::Text(" Hi".to_string())]
        );
        assert_eq!(
            splitter.push("<think>"),
            vec![ThinkSegment::Text("<think>".to_string())]
        );
        assert!(splitter.finish().is_empty());

        // A disabled splitter never reinterprets a leading tag.
        let mut splitter = InlineThinkSplitter::default();
        splitter.disable_if_undecided();
        assert_eq!(
            splitter.push("<think>a</think>b"),
            vec![ThinkSegment::Text("<think>a</think>b".to_string())]
        );
    }

    #[test]
    fn splitter_streams_reasoning_incrementally() {
        let mut splitter = InlineThinkSplitter::default();
        assert!(splitter.push("<think>").is_empty());
        assert_eq!(
            splitter.push("Let me"),
            vec![ThinkSegment::Reasoning("Let me".to_string())]
        );
        // The trailing space is held back until more reasoning arrives.
        assert_eq!(
            splitter.push(" think "),
            vec![ThinkSegment::Reasoning(" think".to_string())]
        );
        assert_eq!(
            splitter.push("hard."),
            vec![ThinkSegment::Reasoning(" hard.".to_string())]
        );
        assert_eq!(
            splitter.push("</think>\n\nDone"),
            vec![ThinkSegment::Text("Done".to_string())]
        );
        assert!(splitter.finish().is_empty());
    }

    #[test]
    fn splitter_matches_split_leading_think_block_table() {
        let table = [
            "<think>a</think>b",
            "<think>reason</think>\n\nanswer",
            "  \n<think>\n  step 1\n  step 2\n</think>\n\nfinal answer\n",
            "<think></think>answer",
            "<think>   </think>  answer",
            "<think>only reasoning</think>",
            "<think>only reasoning</think>\r\n\t ",
            "<think>a < b </th c</think>d",
            "<think>x</think></think>y",
            "<think>x\u{3000}</think>\u{3000}y",
            "<think>多步 推理</think>\n答案",
            "<think>a</think>\n\n<think>b</think>",
            "<think>unterminated  ",
            "<think>  partial close </thi",
            "<think>",
            "\t<think>",
            "plain text",
            "  leading spaces",
        ];
        for text in table {
            let expected = expected_split(text);
            for chunks in all_chunkings(text) {
                let segments = split_chunks(&chunks);
                assert_eq!(join_segments(&segments), expected, "{text:?} {chunks:?}");
            }
        }
    }

    #[test]
    fn splitter_holds_back_trailing_whitespace_before_close() {
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(
            splitter.push("<think> a \n"),
            vec![ThinkSegment::Reasoning("a".to_string())]
        );
        // Whitespace and a partial close tag are both held back.
        assert!(splitter.push("  </thi").is_empty());
        assert_eq!(
            splitter.push("nk>  b"),
            vec![ThinkSegment::Text("b".to_string())]
        );

        // A held-back partial tag that turns out not to be a tag is reasoning.
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(
            splitter.push("<think>x </"),
            vec![ThinkSegment::Reasoning("x".to_string())]
        );
        assert_eq!(
            splitter.push("p> y"),
            vec![ThinkSegment::Reasoning(" </p> y".to_string())]
        );
    }

    #[test]
    fn splitter_flushes_unterminated_think() {
        let mut splitter = InlineThinkSplitter::default();
        assert_eq!(
            splitter.push("<think>still thinking"),
            vec![ThinkSegment::Reasoning("still thinking".to_string())]
        );
        assert!(splitter.push("  \n</th").is_empty());
        assert_eq!(
            splitter.finish(),
            vec![ThinkSegment::Reasoning("  \n</th".to_string())]
        );

        let mut splitter = InlineThinkSplitter::default();
        assert!(splitter.push("<think>  ").is_empty());
        assert!(splitter.finish().is_empty());

        // An undecided buffer is flushed as text.
        let mut splitter = InlineThinkSplitter::default();
        assert!(splitter.push(" <thin").is_empty());
        assert_eq!(
            splitter.finish(),
            vec![ThinkSegment::Text(" <thin".to_string())]
        );
        // After finish everything passes through.
        assert_eq!(
            splitter.push("<think>"),
            vec![ThinkSegment::Text("<think>".to_string())]
        );
    }
}

//! OpenAI Chat Completions codec (decode side): the single implementation of
//! Chat usage, `finish_reason` and response mapping, shared by the
//! Chat→Anthropic and Chat→Responses bridges, streaming and non-streaming.

use super::{Part, Response, StopReason, ToolInput, Usage};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::codex_chat_common::{
    extract_reasoning_field_text, split_leading_think_block,
};
use crate::proxy::providers::transform::normalize_tool_call_id;
use serde_json::Value;

/// Chat `usage` → IR.
///
/// `prompt_tokens` includes cache hits and writes, so both are subtracted to get
/// fresh input. Cache buckets come from the Anthropic-style direct fields first
/// (some compatible servers send them), then OpenAI's nested
/// `prompt_tokens_details` / `input_tokens_details`, then DeepSeek's
/// `prompt_cache_hit_tokens`; a zero bucket is treated as "not reported".
pub(crate) fn decode_usage(usage: Option<&Value>) -> Usage {
    let Some(u) = usage.filter(|v| v.is_object()) else {
        return Usage::default();
    };
    let num = |pointer: &str| u.pointer(pointer).and_then(Value::as_u64);
    let prompt = num("/prompt_tokens").or_else(|| num("/input_tokens"));
    let output = num("/completion_tokens")
        .or_else(|| num("/output_tokens"))
        .unwrap_or(0);
    let cache_read = num("/cache_read_input_tokens")
        .or_else(|| num("/prompt_tokens_details/cached_tokens"))
        .or_else(|| num("/input_tokens_details/cached_tokens"))
        // DeepSeek's documented cache-hit field, last resort: the official
        // endpoint mirrors it into prompt_tokens_details.cached_tokens, but some
        // relays only pass the documented field (#6126).
        .or_else(|| num("/prompt_cache_hit_tokens"))
        .filter(|v| *v > 0);
    let cache_write = num("/cache_creation_input_tokens")
        .or_else(|| num("/prompt_tokens_details/cache_write_tokens"))
        .or_else(|| num("/input_tokens_details/cache_write_tokens"))
        .filter(|v| *v > 0);
    let input = prompt
        .unwrap_or(0)
        .saturating_sub(cache_read.unwrap_or(0))
        .saturating_sub(cache_write.unwrap_or(0));
    Usage {
        input,
        output,
        cache_read,
        cache_write,
        cache_write_breakdown: None,
        reasoning: num("/completion_tokens_details/reasoning_tokens"),
        total: num("/total_tokens"),
        server_tool_use: None,
    }
}

/// Chat `finish_reason` → IR stop reason. A missing finish reason on a
/// response that carries tool calls means `tool_use`.
pub(crate) fn decode_finish_reason(
    finish_reason: Option<&str>,
    has_tool_use: bool,
) -> Option<StopReason> {
    match finish_reason {
        Some("stop") => Some(StopReason::EndTurn),
        Some("length") => Some(StopReason::MaxTokens),
        Some("tool_calls" | "function_call") => Some(StopReason::ToolUse),
        // PROV-24: a filtered answer must not look like a normal empty reply.
        Some("content_filter") => Some(StopReason::Refusal),
        Some(other) => {
            log::warn!("[Chat] Unknown finish_reason `{other}`, using end_turn");
            Some(StopReason::EndTurn)
        }
        None if has_tool_use => Some(StopReason::ToolUse),
        None => None,
    }
}

/// Bridge policy for [`decode_response`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DecodeOptions {
    /// Split a leading `<think>…</think>` block out of string content into a
    /// thinking part (reasoning models served through plain Chat gateways).
    pub split_think_tags: bool,
}

/// Non-streaming Chat Completions response → IR.
///
/// Part order: reasoning, text/refusal, tool calls. Tool-call ids missing from
/// the upstream are synthesized from the call position (PROV-14); arguments are
/// kept raw so each client encoder applies its own parsing rule.
pub(crate) fn decode_response(
    body: &Value,
    options: DecodeOptions,
) -> Result<Response, ProxyError> {
    let choices = body
        .get("choices")
        .and_then(Value::as_array)
        .ok_or_else(|| ProxyError::TransformError("No choices in chat response".to_string()))?;
    let choice = choices
        .first()
        .ok_or_else(|| ProxyError::TransformError("Empty choices in chat response".to_string()))?;
    let message = choice
        .get("message")
        .ok_or_else(|| ProxyError::TransformError("No message in chat choice".to_string()))?;

    let mut reasoning = extract_reasoning_field_text(message);
    let mut content = Vec::new();

    match message.get("content") {
        Some(Value::String(text)) => {
            let mut text = text.clone();
            if options.split_think_tags {
                if let Some((think, answer)) = split_leading_think_block(&text) {
                    if reasoning.is_none() && !think.is_empty() {
                        reasoning = Some(think);
                    }
                    text = answer;
                }
            }
            if !text.is_empty() {
                content.push(Part::Text(text));
            }
        }
        Some(Value::Array(parts)) => {
            for part in parts {
                let field = |key: &str| {
                    part.get(key)
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .map(ToString::to_string)
                };
                match part.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text" | "output_text" => content.extend(field("text").map(Part::Text)),
                    "refusal" => content.extend(field("refusal").map(Part::Refusal)),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    if let Some(refusal) = message
        .get("refusal")
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
    {
        content.push(Part::Refusal(refusal.to_string()));
    }
    if let Some(reasoning) = reasoning.filter(|r| !r.is_empty()) {
        content.insert(
            0,
            Part::Thinking {
                text: reasoning,
                signature: None,
            },
        );
    }

    let mut has_tool_use = false;
    if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
        has_tool_use = !tool_calls.is_empty();
        for (index, call) in tool_calls.iter().enumerate() {
            let function = call.get("function").unwrap_or(&Value::Null);
            content.push(Part::ToolUse {
                id: normalize_tool_call_id(call.get("id").and_then(Value::as_str), index),
                name: function
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                input: ToolInput::Raw(function.get("arguments").cloned()),
            });
        }
    }
    // Legacy single `function_call`.
    if !has_tool_use {
        if let Some(function_call) = message.get("function_call") {
            let name = function_call
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let arguments = function_call.get("arguments");
            if !name.is_empty() || arguments.is_some() {
                content.push(Part::ToolUse {
                    id: normalize_tool_call_id(function_call.get("id").and_then(Value::as_str), 0),
                    name: name.to_string(),
                    input: ToolInput::Raw(arguments.cloned()),
                });
                has_tool_use = true;
            }
        }
    }

    Ok(Response {
        id: body
            .get("id")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        model: body
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        created: body.get("created").and_then(Value::as_u64),
        content,
        stop: decode_finish_reason(
            choice.get("finish_reason").and_then(Value::as_str),
            has_tool_use,
        ),
        usage: decode_usage(body.get("usage")),
    })
}

/// Whether one Chat stream chunk is an upstream error (CCS-056).
///
/// `event: error` blocks always are; their message falls back to a generic
/// text when the payload has none. A data-only chunk counts only when its
/// `error` is a non-empty string or an object with a non-empty `message`,
/// `detail`, `code` or `type`: one-api/new-api style relays put `error: null`
/// (or `{}`, `""`, `false`, `{"message":""}`) on every normal chunk.
/// Returns `(message, error_type)`.
pub(crate) fn chunk_error(
    event_name: Option<&str>,
    chunk: &Value,
) -> Option<(String, Option<String>)> {
    fn text(value: Option<&Value>) -> Option<&str> {
        value
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }
    fn kind(error: &Value) -> Option<String> {
        ["type", "status", "code"]
            .into_iter()
            .find_map(|key| text(error.get(key)).map(ToString::to_string))
            .or_else(|| match error.get("code") {
                Some(Value::Number(number)) => Some(number.to_string()),
                _ => None,
            })
    }
    fn message(error: &Value) -> Option<&str> {
        text(Some(error))
            .or_else(|| text(error.get("message")))
            .or_else(|| text(error.get("detail")))
    }

    let error = chunk.get("error");
    let is_error_event = event_name.is_some_and(|name| name.eq_ignore_ascii_case("error"));
    let reportable = error.is_some_and(|error| message(error).is_some() || kind(error).is_some());
    if !is_error_event && !reportable {
        return None;
    }
    let source = error.filter(|_| reportable).unwrap_or(chunk);
    let error_type = kind(source);
    let message = message(source)
        .map(ToString::to_string)
        .or_else(|| {
            error_type
                .as_deref()
                .map(|kind| format!("upstream error ({kind})"))
        })
        .unwrap_or_else(|| "upstream error event in SSE stream".to_string());
    Some((message, error_type))
}

/// One Chat stream chunk in canonical form, shared by the Chat stream readers
/// (CCS-056), so that gateway shape variants convert like the standard form:
///
/// - an empty `id` / `model` placeholder is dropped;
/// - a choice without a usable `delta` uses its `message` (fake-streaming
///   relays that wrap a whole completion in one event);
/// - array `content` is joined from its text parts; `refusal` (string or
///   part) is visible text, as in the non-streaming aggregator;
/// - every reasoning form (`reasoning_content`, `reasoning` string or object,
///   `reasoning_details`, or both keys at once) becomes one
///   `reasoning_content` string;
/// - a legacy `function_call` delta becomes `tool_calls[0]`.
pub(crate) fn chat_chunk(chunk: &Value) -> Value {
    let mut chunk = chunk.clone();
    let Some(object) = chunk.as_object_mut() else {
        return chunk;
    };
    for key in ["id", "model"] {
        if object
            .get(key)
            .is_some_and(|value| value.as_str().is_none_or(|text| text.trim().is_empty()))
        {
            object.remove(key);
        }
    }
    if let Some(choices) = object.get_mut("choices").and_then(Value::as_array_mut) {
        for choice in choices.iter_mut().filter(|choice| choice.is_object()) {
            let delta_usable = choice
                .get("delta")
                .and_then(Value::as_object)
                .is_some_and(|delta| !delta.is_empty());
            let payload = if delta_usable {
                choice.get("delta")
            } else {
                choice
                    .get("message")
                    .filter(|message| message.is_object())
                    .or_else(|| choice.get("delta"))
            };
            let delta = canonical_delta(payload);
            let choice = choice.as_object_mut().expect("filtered to objects");
            choice.remove("message");
            choice.insert("delta".to_string(), delta);
        }
    }
    chunk
}

fn canonical_delta(payload: Option<&Value>) -> Value {
    let mut delta = serde_json::Map::new();
    let Some(payload) = payload.and_then(Value::as_object) else {
        return Value::Object(delta);
    };
    let payload_value = Value::Object(payload.clone());
    for (key, value) in payload {
        if !matches!(
            key.as_str(),
            "content"
                | "refusal"
                | "reasoning"
                | "reasoning_content"
                | "reasoning_details"
                | "function_call"
        ) {
            delta.insert(key.clone(), value.clone());
        }
    }

    let mut content: Option<String> = None;
    let mut push = |text: &str| content.get_or_insert_with(String::new).push_str(text);
    match payload.get("content") {
        Some(Value::String(text)) => push(text),
        Some(Value::Array(parts)) => {
            for part in parts {
                let field = match part.get("type").and_then(Value::as_str) {
                    Some("refusal") => "refusal",
                    _ => "text",
                };
                if let Some(text) = part.get(field).and_then(Value::as_str) {
                    push(text);
                }
            }
        }
        _ => {}
    }
    if let Some(refusal) = payload.get("refusal").and_then(Value::as_str) {
        push(refusal);
    }
    if let Some(content) = content {
        delta.insert("content".to_string(), Value::String(content));
    }
    if let Some(reasoning) = extract_reasoning_field_text(&payload_value) {
        delta.insert("reasoning_content".to_string(), Value::String(reasoning));
    }
    // Tool-call fields in a non-standard type (a string index, object
    // arguments) would make a typed reader drop the whole chunk.
    if let Some(calls) = delta.get_mut("tool_calls").and_then(Value::as_array_mut) {
        for call in calls.iter_mut().filter_map(Value::as_object_mut) {
            match call.get("index") {
                Some(Value::String(text)) => match text.trim().parse::<u64>() {
                    Ok(index) => {
                        call.insert("index".to_string(), index.into());
                    }
                    Err(_) => {
                        call.remove("index");
                    }
                },
                Some(value) if !value.is_u64() && !value.is_null() => {
                    call.remove("index");
                }
                _ => {}
            }
            if call
                .get("id")
                .is_some_and(|id| !id.is_string() && !id.is_null())
            {
                call.remove("id");
            }
            if let Some(function) = call.get_mut("function").and_then(Value::as_object_mut) {
                if let Some(arguments) = function
                    .get("arguments")
                    .filter(|value| !value.is_string() && !value.is_null())
                {
                    let text = arguments.to_string();
                    function.insert("arguments".to_string(), Value::String(text));
                }
                if function
                    .get("name")
                    .is_some_and(|name| !name.is_string() && !name.is_null())
                {
                    function.remove("name");
                }
            }
        }
    }
    if delta.get("tool_calls").is_none_or(Value::is_null) {
        if let Some(function_call) = payload.get("function_call").filter(|f| f.is_object()) {
            let mut call = serde_json::json!({
                "index": 0,
                "type": "function",
                "function": {
                    "name": function_call.get("name").cloned().unwrap_or(Value::Null),
                    "arguments": function_call.get("arguments").cloned().unwrap_or(Value::Null),
                },
            });
            if let Some(id) = function_call.get("id").filter(|id| id.is_string()) {
                call["id"] = id.clone();
            }
            delta.insert("tool_calls".to_string(), Value::Array(vec![call]));
        }
    }
    Value::Object(delta)
}

/// A non-streaming `chat.completion` body rendered as the equivalent Chat
/// stream: one chunk whose delta carries the whole message, then `[DONE]`
/// (CCS-055, for gateways that ignore `stream: true`). A body without
/// `choices` (an error envelope) is forwarded as a single data event so the
/// stream converters report it.
pub(crate) fn completion_as_sse(body: Value) -> bytes::Bytes {
    let Some(choices) = body.get("choices").and_then(Value::as_array) else {
        return crate::proxy::sse::encode_data(&body);
    };
    let choices: Vec<Value> = choices
        .iter()
        .enumerate()
        .map(|(position, choice)| {
            let mut delta = choice
                .get("message")
                .or_else(|| choice.get("delta"))
                .filter(|message| message.is_object())
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            if let Some(parts) = delta.get("content").and_then(Value::as_array) {
                let text: String = parts
                    .iter()
                    .filter(|part| {
                        matches!(
                            part.get("type").and_then(Value::as_str),
                            Some("text" | "output_text")
                        )
                    })
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect();
                delta["content"] = Value::String(text);
            }
            if let Some(calls) = delta.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for (index, call) in calls.iter_mut().enumerate() {
                    if let Some(call) = call.as_object_mut() {
                        call.entry("index").or_insert_with(|| index.into());
                    }
                }
            }
            serde_json::json!({
                "index": choice.get("index").cloned().unwrap_or_else(|| position.into()),
                "delta": delta,
                "finish_reason": choice.get("finish_reason").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let mut chunk = serde_json::json!({
        "id": body.get("id").cloned().unwrap_or(Value::Null),
        "object": "chat.completion.chunk",
        "model": body.get("model").cloned().unwrap_or(Value::Null),
        "choices": choices,
    });
    if let Some(created) = body.get("created") {
        chunk["created"] = created.clone();
    }
    if let Some(usage) = body.get("usage").filter(|usage| !usage.is_null()) {
        chunk["usage"] = usage.clone();
    }
    let mut out = crate::proxy::sse::encode_data(&chunk).to_vec();
    out.extend_from_slice(b"data: [DONE]\n\n");
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::providers::transform::openai_to_anthropic;
    use crate::proxy::providers::transform_codex_chat::chat_usage_to_responses_usage;
    use serde_json::json;

    /// DeepSeek relays that only send the documented `prompt_cache_hit_tokens`
    /// keep their cache hits on every Chat bridge (#6126, CCS-019).
    #[test]
    fn deepseek_cache_hit_field_reaches_every_chat_bridge() {
        let usage = json!({
            "prompt_tokens": 1000,
            "completion_tokens": 100,
            "prompt_cache_hit_tokens": 600,
            "prompt_cache_miss_tokens": 400
        });
        let decoded = decode_usage(Some(&usage));
        assert_eq!(decoded.cache_read, Some(600));
        assert_eq!(decoded.input, 400);

        let responses = chat_usage_to_responses_usage(Some(&usage));
        assert_eq!(responses["input_tokens"], 1000);
        assert_eq!(responses["input_tokens_details"]["cached_tokens"], 600);

        let anthropic = openai_to_anthropic(json!({
            "id": "c", "model": "deepseek-v4-flash",
            "choices": [{"message": {"role": "assistant", "content": "ok"},
                "finish_reason": "stop"}],
            "usage": usage
        }))
        .unwrap();
        assert_eq!(anthropic["usage"]["input_tokens"], 400);
        assert_eq!(anthropic["usage"]["cache_read_input_tokens"], 600);

        // A standard field still wins over the DeepSeek fallback.
        let standard = json!({
            "prompt_tokens": 1000,
            "prompt_tokens_details": {"cached_tokens": 500},
            "prompt_cache_hit_tokens": 600
        });
        assert_eq!(decode_usage(Some(&standard)).cache_read, Some(500));
    }

    /// One `content_filter` policy for every Chat path (CCS-019): refusal.
    #[test]
    fn content_filter_is_a_refusal() {
        assert_eq!(
            decode_finish_reason(Some("content_filter"), false),
            Some(StopReason::Refusal)
        );
    }

    // ---- CCS-056: chunk_error / chat_chunk ----

    #[test]
    fn chunk_error_ignores_placeholders() {
        use serde_json::json;
        for placeholder in [
            json!(null),
            json!({}),
            json!(""),
            json!("  "),
            json!(false),
            json!({"message": ""}),
            json!({"message": null, "type": ""}),
        ] {
            let chunk = json!({"choices": [], "error": placeholder});
            assert_eq!(chunk_error(None, &chunk), None, "{placeholder}");
        }
    }

    #[test]
    fn chunk_error_reports_real_errors_with_their_text() {
        use serde_json::json;
        let chunk = json!({"error": {"message": "quota exceeded", "type": "insufficient_quota"}});
        assert_eq!(
            chunk_error(None, &chunk),
            Some((
                "quota exceeded".to_string(),
                Some("insufficient_quota".to_string())
            ))
        );
        assert_eq!(
            chunk_error(None, &json!({"error": "boom"})),
            Some(("boom".to_string(), None))
        );
        assert_eq!(
            chunk_error(None, &json!({"error": {"detail": "denied"}})),
            Some(("denied".to_string(), None))
        );
        // A code alone is reportable, with a message that is never "{}"/"null".
        assert_eq!(
            chunk_error(None, &json!({"error": {"code": 429}})),
            Some(("upstream error (429)".to_string(), Some("429".to_string())))
        );
    }

    #[test]
    fn chunk_error_event_error_always_fails_with_non_empty_message() {
        use serde_json::json;
        let (message, kind) = chunk_error(Some("error"), &json!({"foo": 1})).unwrap();
        assert_eq!(message, "upstream error event in SSE stream");
        assert_eq!(kind, None);
        let (message, kind) = chunk_error(
            Some("error"),
            &json!({"message": "overloaded", "type": "x"}),
        )
        .unwrap();
        assert_eq!(
            (message.as_str(), kind.as_deref()),
            ("overloaded", Some("x"))
        );
        let (message, _) = chunk_error(Some("error"), &json!({"error": null})).unwrap();
        assert!(!message.is_empty() && message != "null");
    }

    #[test]
    fn chat_chunk_canonicalizes_gateway_shapes() {
        use serde_json::json;
        let chunk = chat_chunk(&json!({
            "id": "",
            "model": "",
            "choices": [
                {"index": 0, "delta": {}, "message": {
                    "role": "assistant",
                    "content": [{"type": "text", "text": "a"}, {"type": "refusal", "refusal": "b"}],
                    "refusal": "c",
                    "reasoning_content": "r",
                    "reasoning": {"content": "ignored"}
                }, "finish_reason": "stop"}
            ]
        }));
        assert!(chunk.get("id").is_none());
        assert!(chunk.get("model").is_none());
        assert_eq!(
            chunk["choices"][0],
            json!({"index": 0, "finish_reason": "stop", "delta": {
                "role": "assistant", "content": "abc", "reasoning_content": "r"
            }})
        );

        let legacy = chat_chunk(&json!({"choices": [{"delta": {
            "function_call": {"name": "f", "arguments": "{}"}
        }}]}));
        assert_eq!(
            legacy["choices"][0]["delta"]["tool_calls"],
            json!([{"index": 0, "type": "function", "function": {"name": "f", "arguments": "{}"}}])
        );

        let odd_tool_call = chat_chunk(&json!({"choices": [{"delta": {"tool_calls": [
            {"index": "1", "id": 7, "function": {"name": "f", "arguments": {"a": 1}}}
        ]}}]}));
        assert_eq!(
            odd_tool_call["choices"][0]["delta"]["tool_calls"],
            json!([{"index": 1, "function": {"name": "f", "arguments": "{\"a\":1}"}}])
        );

        let object_reasoning = chat_chunk(&json!({"choices": [{"delta": {
            "reasoning": {"text": "t"}, "reasoning_details": [{"text": "x"}]
        }}]}));
        assert_eq!(
            object_reasoning["choices"][0]["delta"],
            json!({"reasoning_content": "t"})
        );
    }
}

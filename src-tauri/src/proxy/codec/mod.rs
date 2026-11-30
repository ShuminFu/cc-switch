//! Canonical protocol vocabulary shared by every bridge (CCS-201).
//!
//! The protocol bridges (Anthropic ↔ Chat ↔ Responses ↔ Gemini) used to
//! re-implement the same small mappings in each module, and the copies
//! drifted (cache-token accounting in particular). This module is the single
//! source for:
//! * cache read/write token extraction from any usage object,
//! * stop/finish-reason mapping between protocols, and
//! * the Anthropic message envelope every `* → Anthropic` bridge returns.

use serde_json::{json, Value};

pub(crate) mod anthropic_sse;
pub(crate) mod chat;
pub(crate) mod model;
pub(crate) mod protocol;
pub(crate) mod responses;
pub(crate) mod stream;
pub(crate) mod tools;

/// Reads a non-null unsigned integer at `pointer`.
fn u32_at(usage: &Value, pointer: &str) -> Option<u32> {
    usage
        .pointer(pointer)
        .and_then(Value::as_u64)
        .map(|v| v as u32)
}

/// Cache-read (cache hit) tokens. Precedence: Anthropic-style direct field
/// (also returned by compatible servers), then Responses
/// `input_tokens_details.cached_tokens`, then Chat
/// `prompt_tokens_details.cached_tokens`. Null fields are skipped.
pub fn cache_read_tokens(usage: &Value) -> Option<u32> {
    u32_at(usage, "/cache_read_input_tokens")
        .or_else(|| u32_at(usage, "/input_tokens_details/cached_tokens"))
        .or_else(|| u32_at(usage, "/prompt_tokens_details/cached_tokens"))
}

/// Cache-write (cache creation) tokens, same precedence as
/// [`cache_read_tokens`].
pub fn cache_write_tokens(usage: &Value) -> Option<u32> {
    u32_at(usage, "/cache_creation_input_tokens")
        .or_else(|| u32_at(usage, "/input_tokens_details/cache_write_tokens"))
        .or_else(|| u32_at(usage, "/prompt_tokens_details/cache_write_tokens"))
}

/// Canonical token usage. `fresh_input` never includes cached tokens
/// (Anthropic semantics); protocols whose input count includes cache hits
/// (OpenAI Chat/Responses, Gemini) are normalised on the way in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CanonicalUsage {
    pub fresh_input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl CanonicalUsage {
    /// OpenAI Chat `usage` (`prompt_tokens` includes cache hits). Direct
    /// Anthropic-style cache fields win over `prompt_tokens_details`; cache
    /// writes also accept the Responses-style `input_tokens_details`.
    pub fn from_chat(usage: &Value) -> Self {
        let first = |pointers: &[&str]| {
            pointers
                .iter()
                .find_map(|p| usage.pointer(p).and_then(Value::as_u64))
                .unwrap_or(0)
        };
        let cache_read = first(&[
            "/cache_read_input_tokens",
            "/prompt_tokens_details/cached_tokens",
        ]);
        let cache_write = first(&[
            "/cache_creation_input_tokens",
            "/prompt_tokens_details/cache_write_tokens",
            "/input_tokens_details/cache_write_tokens",
        ]);
        Self {
            fresh_input: first(&["/prompt_tokens"])
                .saturating_sub(cache_read)
                .saturating_sub(cache_write),
            output: first(&["/completion_tokens"]),
            cache_read,
            cache_write,
        }
    }

    /// OpenAI-style usage whose input count includes cache read and write
    /// tokens (the three buckets are disjoint after subtraction).
    pub fn from_inclusive_input(input_including_cache: u64, output: u64, usage: &Value) -> Self {
        let cache_read = cache_read_tokens(usage).unwrap_or(0) as u64;
        let cache_write = cache_write_tokens(usage).unwrap_or(0) as u64;
        Self {
            fresh_input: input_including_cache
                .saturating_sub(cache_read)
                .saturating_sub(cache_write),
            output,
            cache_read,
            cache_write,
        }
    }

    /// Gemini `usageMetadata`: `promptTokenCount` includes
    /// `cachedContentTokenCount`, and output is `totalTokenCount - prompt`.
    pub fn from_gemini(usage: &Value) -> Self {
        let get = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
        let prompt = get("promptTokenCount");
        let cached = get("cachedContentTokenCount");
        Self {
            fresh_input: prompt.saturating_sub(cached),
            output: get("totalTokenCount").saturating_sub(prompt),
            cache_read: cached,
            cache_write: 0,
        }
    }

    /// Anthropic `usage` JSON; cache fields are only present when non-zero.
    pub fn to_anthropic_json(self) -> Value {
        let mut out = serde_json::json!({
            "input_tokens": self.fresh_input,
            "output_tokens": self.output,
        });
        if self.cache_read > 0 {
            out["cache_read_input_tokens"] = serde_json::json!(self.cache_read);
        }
        if self.cache_write > 0 {
            out["cache_creation_input_tokens"] = serde_json::json!(self.cache_write);
        }
        out
    }
}

/// The string at `value[key]`, if it is one.
pub(crate) fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Copies `body[from]` to `result[to]` for each present field, in order.
pub(crate) fn copy_fields(result: &mut Value, body: &Value, fields: &[(&str, &str)]) {
    for (from, to) in fields {
        if let Some(value) = body.get(*from) {
            result[*to] = value.clone();
        }
    }
}

/// Anthropic request `tools` without `BatchTool` entries, as
/// `(name, description, input_schema)`.
pub(crate) fn anthropic_tools(body: &Value) -> Vec<(&str, Option<&Value>, Value)> {
    let tools = body.get("tools").and_then(Value::as_array);
    tools
        .into_iter()
        .flatten()
        .filter(|tool| str_at(tool, "type") != Some("BatchTool"))
        .map(|tool| {
            let schema = tool
                .get("input_schema")
                .cloned()
                .unwrap_or_else(|| json!({}));
            (
                str_at(tool, "name").unwrap_or(""),
                tool.get("description"),
                schema,
            )
        })
        .collect()
}

/// `data:<media_type>;base64,<data>`.
pub(crate) fn data_url(media_type: &str, data: &str) -> String {
    format!("data:{media_type};base64,{data}")
}

/// Splits a `data:` URL into its media type (first `;` segment) and payload.
pub(crate) fn parse_data_url(url: &str) -> Option<(&str, &str)> {
    let (meta, data) = url.strip_prefix("data:")?.split_once(',')?;
    Some((meta.split(';').next().unwrap_or_default(), data))
}

/// Whether `url` is an absolute http(s) URL.
pub(crate) fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Opaque bridge envelope `{prefix}{base64url(json)}` carrying one protocol's
/// block through the other protocol's opaque field (signatures, encrypted content).
pub(crate) fn seal_envelope(prefix: &str, value: &Value) -> Option<String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    let bytes = serde_json::to_vec(value).ok()?;
    Some(format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

/// Inverse of [`seal_envelope`]; `None` for foreign or malformed envelopes.
pub(crate) fn open_envelope(prefix: &str, sealed: &str) -> Option<Value> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    let bytes = URL_SAFE_NO_PAD.decode(sealed.strip_prefix(prefix)?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Whether a reasoning effort value explicitly turns reasoning off.
pub(crate) fn effort_disables_reasoning(effort: &str) -> bool {
    matches!(
        effort.trim().to_ascii_lowercase().as_str(),
        "none" | "off" | "disabled"
    )
}

/// A non-streaming Anthropic Messages response.
pub(crate) fn anthropic_message(
    id: &str,
    model: &str,
    content: Vec<Value>,
    stop_reason: Value,
    usage: Value,
) -> Value {
    json!({
        "id": id,
        "type": "message",
        "role": "assistant",
        "content": content,
        "model": model,
        "stop_reason": stop_reason,
        "stop_sequence": null,
        "usage": usage
    })
}

/// Appends an Anthropic text block when `text` is present and non-empty.
pub(crate) fn push_text_block(content: &mut Vec<Value>, text: Option<&str>) {
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        content.push(json!({ "type": "text", "text": text }));
    }
}

/// Canonical stop reason (Anthropic vocabulary is the canonical one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    ToolUse,
    Refusal,
}

impl StopReason {
    pub fn as_anthropic(self) -> &'static str {
        match self {
            StopReason::EndTurn => "end_turn",
            StopReason::MaxTokens => "max_tokens",
            StopReason::ToolUse => "tool_use",
            StopReason::Refusal => "refusal",
        }
    }

    /// OpenAI Chat `finish_reason`.
    pub fn from_openai_finish(reason: &str) -> Self {
        match reason {
            "tool_calls" | "function_call" => StopReason::ToolUse,
            "length" => StopReason::MaxTokens,
            "stop" | "content_filter" => StopReason::EndTurn,
            other => {
                log::warn!("[codec] Unknown OpenAI finish_reason `{other}`, using end_turn");
                StopReason::EndTurn
            }
        }
    }

    /// Gemini `finishReason`. `blocked` is set when the prompt itself was
    /// blocked (promptFeedback.blockReason).
    pub fn from_gemini_finish(reason: Option<&str>, has_tool_use: bool, blocked: bool) -> Self {
        if blocked {
            return StopReason::Refusal;
        }
        match reason {
            Some("MAX_TOKENS") => StopReason::MaxTokens,
            Some("SAFETY")
            | Some("RECITATION")
            | Some("SPII")
            | Some("BLOCKLIST")
            | Some("PROHIBITED_CONTENT") => StopReason::Refusal,
            Some("STOP") | Some("FINISH_REASON_UNSPECIFIED") | None => {
                if has_tool_use {
                    StopReason::ToolUse
                } else {
                    StopReason::EndTurn
                }
            }
            Some(other) => {
                log::warn!("[codec] Unknown Gemini finishReason `{other}`");
                if has_tool_use {
                    StopReason::ToolUse
                } else {
                    StopReason::EndTurn
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cache_tokens_follow_one_precedence_and_skip_nulls() {
        assert_eq!(
            cache_read_tokens(&json!({"cache_read_input_tokens": 5})),
            Some(5)
        );
        assert_eq!(
            cache_read_tokens(&json!({"input_tokens_details": {"cached_tokens": 7}})),
            Some(7)
        );
        assert_eq!(
            cache_read_tokens(&json!({"prompt_tokens_details": {"cached_tokens": 9}})),
            Some(9)
        );
        // a null direct field must not hide the nested value
        assert_eq!(
            cache_read_tokens(
                &json!({"cache_read_input_tokens": null, "prompt_tokens_details": {"cached_tokens": 3}})
            ),
            Some(3)
        );
        assert_eq!(
            cache_write_tokens(&json!({"prompt_tokens_details": {"cache_write_tokens": 4}})),
            Some(4)
        );
        assert_eq!(cache_write_tokens(&json!({})), None);
    }

    #[test]
    fn canonical_usage_normalises_inclusive_inputs() {
        let chat =
            json!({"prompt_tokens_details": {"cached_tokens": 30, "cache_write_tokens": 10}});
        let u = CanonicalUsage::from_inclusive_input(100, 7, &chat);
        assert_eq!(
            u.to_anthropic_json(),
            json!({"input_tokens": 60, "output_tokens": 7, "cache_read_input_tokens": 30, "cache_creation_input_tokens": 10})
        );
        let gemini =
            json!({"promptTokenCount": 50, "totalTokenCount": 65, "cachedContentTokenCount": 20});
        assert_eq!(
            CanonicalUsage::from_gemini(&gemini).to_anthropic_json(),
            json!({"input_tokens": 30, "output_tokens": 15, "cache_read_input_tokens": 20})
        );
    }

    #[test]
    fn stop_reason_mappings() {
        assert_eq!(
            StopReason::from_openai_finish("tool_calls").as_anthropic(),
            "tool_use"
        );
        assert_eq!(
            StopReason::from_openai_finish("length").as_anthropic(),
            "max_tokens"
        );
        assert_eq!(
            StopReason::from_gemini_finish(Some("SAFETY"), true, false),
            StopReason::Refusal
        );
        assert_eq!(
            StopReason::from_gemini_finish(None, true, false),
            StopReason::ToolUse
        );
        assert_eq!(
            StopReason::from_gemini_finish(Some("STOP"), false, true),
            StopReason::Refusal
        );
    }
}

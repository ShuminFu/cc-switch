//! Canonical protocol vocabulary shared by every bridge (CCS-201).
//!
//! The protocol bridges (Anthropic ↔ Chat ↔ Responses ↔ Gemini) used to
//! re-implement the same small mappings in each module, and the copies
//! drifted (cache-token accounting in particular). This module is the single
//! source for:
//! * cache read/write token extraction from any usage object, and
//! * stop/finish-reason mapping between protocols.

use serde_json::Value;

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

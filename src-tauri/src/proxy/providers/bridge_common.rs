//! Leaf mappers shared by the protocol bridges (REF-04, step 1).
//!
//! The point-to-point transforms in `transform*.rs` / `streaming*.rs` used to
//! carry their own copies of these tables; every bridge fix had to be applied
//! to each copy. New shared mappers go here, each with a golden table test.

/// OpenAI Chat Completions `finish_reason` → Anthropic `stop_reason`.
///
/// `context` only labels the warning logged for unknown values.
pub(crate) fn openai_finish_reason_to_anthropic(reason: &str, context: &str) -> &'static str {
    match reason {
        "stop" => "end_turn",
        "length" => "max_tokens",
        "tool_calls" | "function_call" => "tool_use",
        "content_filter" => "end_turn",
        other => {
            log::warn!("[{context}] Unknown finish_reason: {other}");
            "end_turn"
        }
    }
}

/// Protocol-neutral token counts (REF-04 usage IR). All four buckets are
/// mutually exclusive: `fresh_input + cache_read + cache_write` is the full
/// prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TokenCounts {
    pub fresh_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl TokenCounts {
    /// From OpenAI-style usage whose `prompt_tokens` *includes* cached tokens.
    pub(crate) fn from_openai_inclusive(
        prompt_tokens: u64,
        cache_read: u64,
        cache_write: u64,
        output: u64,
    ) -> Self {
        Self {
            fresh_input: prompt_tokens
                .saturating_sub(cache_read)
                .saturating_sub(cache_write),
            cache_read,
            cache_write,
            output,
        }
    }

    /// Parse OpenAI Chat Completions `usage` JSON. Direct `cache_*_input_tokens`
    /// fields (compatible gateways) win over the nested OpenAI details.
    pub(crate) fn from_openai_chat_usage_json(usage: &serde_json::Value) -> Self {
        let cache_read = usage
            .get("cache_read_input_tokens")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                usage
                    .pointer("/prompt_tokens_details/cached_tokens")
                    .and_then(|v| v.as_u64())
            })
            .unwrap_or(0);
        let cache_write = usage
            .get("cache_creation_input_tokens")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                usage
                    .pointer("/prompt_tokens_details/cache_write_tokens")
                    .or_else(|| usage.pointer("/input_tokens_details/cache_write_tokens"))
                    .and_then(|v| v.as_u64())
            })
            .unwrap_or(0);
        let prompt = usage
            .get("prompt_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output = usage
            .get("completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        Self::from_openai_inclusive(prompt, cache_read, cache_write, output)
    }

    /// Render as Anthropic Messages `usage` (cache fields only when non-zero).
    pub(crate) fn to_anthropic_json(self) -> serde_json::Value {
        let mut usage = serde_json::json!({
            "input_tokens": self.fresh_input,
            "output_tokens": self.output,
        });
        if self.cache_read > 0 {
            usage["cache_read_input_tokens"] = serde_json::json!(self.cache_read);
        }
        if self.cache_write > 0 {
            usage["cache_creation_input_tokens"] = serde_json::json!(self.cache_write);
        }
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_usage_to_anthropic_golden_cases() {
        let cases = [
            (
                serde_json::json!({"prompt_tokens": 10, "completion_tokens": 5}),
                serde_json::json!({"input_tokens": 10, "output_tokens": 5}),
            ),
            (
                serde_json::json!({"prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": {"cached_tokens": 80}}),
                serde_json::json!({"input_tokens": 20, "output_tokens": 7, "cache_read_input_tokens": 80}),
            ),
            (
                serde_json::json!({"prompt_tokens": 100, "completion_tokens": 1, "cache_read_input_tokens": 60, "prompt_tokens_details": {"cached_tokens": 99, "cache_write_tokens": 10}}),
                serde_json::json!({"input_tokens": 30, "output_tokens": 1, "cache_read_input_tokens": 60, "cache_creation_input_tokens": 10}),
            ),
            (
                serde_json::json!({"prompt_tokens": 5, "cache_read_input_tokens": 50}),
                serde_json::json!({"input_tokens": 0, "output_tokens": 0, "cache_read_input_tokens": 50}),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                TokenCounts::from_openai_chat_usage_json(&input).to_anthropic_json(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn openai_finish_reason_golden_table() {
        for (input, expected) in [
            ("stop", "end_turn"),
            ("length", "max_tokens"),
            ("tool_calls", "tool_use"),
            ("function_call", "tool_use"),
            ("content_filter", "end_turn"),
            ("something_new", "end_turn"),
        ] {
            assert_eq!(
                openai_finish_reason_to_anthropic(input, "test"),
                expected,
                "{input}"
            );
        }
    }
}

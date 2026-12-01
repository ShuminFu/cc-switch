//! Local input-token estimate for `/v1/messages/count_tokens` (CCS-709).
//!
//! Used when the upstream cannot count: the provider is reached through a
//! protocol bridge (OpenAI Chat / Responses, Gemini), or an Anthropic-style
//! gateway does not implement the endpoint. There is no tokenizer in the
//! binary; the estimate walks the request (system, messages, tool calls and
//! results, tool definitions, images) and applies a per-family table of
//! characters per token, CJK tokens per character and fixed per-message,
//! per-request and per-image overheads. The tables are calibrated on short
//! English and CJK samples of each family; expect roughly ±10–15 % on
//! ordinary prose and code, more on unusual text. The response is marked
//! `x-cc-switch-token-count: estimated` so clients can tell.
//!
//! CCS-1312: the estimate is calibrated from real usage. Every answered
//! request reports its input tokens; [`Calibration`] keeps an EWMA of
//! `actual input / raw estimate` per (app, provider, model family), where the
//! raw estimate is the request-size walk routing and TPM limits already do
//! (`RequestContext::token_estimate`). Once a pair has
//! [`MIN_CALIBRATION_SAMPLES`] observations, a local count is that raw
//! estimate times the ratio, reported as
//! `x-cc-switch-token-count: estimated;ratio=1.234`.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

/// Observations before a calibrated ratio is used.
pub const MIN_CALIBRATION_SAMPLES: u32 = 5;
/// Weight of a new observation in the EWMA.
const CALIBRATION_ALPHA: f64 = 0.3;
/// Calibrated pairs kept at most.
const MAX_CALIBRATED: usize = 2048;

/// The family part of a model id: its leading alphabetic segments
/// (`claude-sonnet-4-5` → `claude-sonnet`, `gpt-4o` → `gpt`,
/// `vendor/gemini-2.5-pro` → `gemini`).
pub fn model_family(model: &str) -> String {
    let tail = model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase();
    let family: Vec<&str> = tail
        .split(['-', '_', '.', ':', ' '])
        .take_while(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphabetic()))
        .take(2)
        .collect();
    if family.is_empty() {
        tail
    } else {
        family.join("-")
    }
}

#[derive(Debug, Clone, Copy)]
struct Ratio {
    value: f64,
    samples: u32,
}

/// Observed actual / estimated input tokens per (app, provider, family).
#[derive(Default)]
pub struct Calibration {
    ratios: Mutex<HashMap<(String, String, String), Ratio>>,
}

impl Calibration {
    /// Records that a request estimated at `raw_estimate` tokens used
    /// `actual_input` input tokens (cache reads and writes included).
    pub fn observe(
        &self,
        app: &str,
        provider: &str,
        model: &str,
        raw_estimate: u64,
        actual_input: u64,
    ) {
        if raw_estimate == 0 || actual_input == 0 {
            return;
        }
        let observed = (actual_input as f64 / raw_estimate as f64).clamp(0.05, 20.0);
        let key = (app.to_string(), provider.to_string(), model_family(model));
        let mut map = self.ratios.lock().unwrap_or_else(|e| e.into_inner());
        if !map.contains_key(&key) && map.len() >= MAX_CALIBRATED {
            // Forget the least observed pair to make room.
            if let Some(victim) = map
                .iter()
                .min_by_key(|(_, r)| r.samples)
                .map(|(k, _)| k.clone())
            {
                map.remove(&victim);
            }
        }
        map.entry(key)
            .and_modify(|r| {
                r.value = (1.0 - CALIBRATION_ALPHA) * r.value + CALIBRATION_ALPHA * observed;
                r.samples = r.samples.saturating_add(1);
            })
            .or_insert(Ratio {
                value: observed,
                samples: 1,
            });
    }

    /// The calibrated ratio of a pair, once it has enough observations.
    pub fn ratio(&self, app: &str, provider: &str, model: &str) -> Option<f64> {
        let key = (app.to_string(), provider.to_string(), model_family(model));
        let map = self.ratios.lock().unwrap_or_else(|e| e.into_inner());
        map.get(&key)
            .filter(|r| r.samples >= MIN_CALIBRATION_SAMPLES)
            .map(|r| r.value)
    }

    /// `raw_estimate` scaled by the pair's ratio, with the ratio; `None`
    /// while uncalibrated.
    pub fn calibrated(
        &self,
        app: &str,
        provider: &str,
        model: &str,
        raw_estimate: u64,
    ) -> Option<(u64, f64)> {
        let ratio = self.ratio(app, provider, model)?;
        Some((
            ((raw_estimate as f64) * ratio).round().max(1.0) as u64,
            ratio,
        ))
    }
}

/// The process-wide calibration.
pub fn calibration() -> &'static Calibration {
    static CALIBRATION: std::sync::OnceLock<Calibration> = std::sync::OnceLock::new();
    CALIBRATION.get_or_init(Calibration::default)
}

/// Header telling the client where a token count came from.
pub const SOURCE_HEADER: &str = "x-cc-switch-token-count";

/// Tokenizer family of the upstream that will see the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Anthropic,
    OpenAi,
    Gemini,
}

impl Family {
    /// Family of a Claude provider's upstream API format.
    pub fn for_api_format(format: super::kinds::ApiFormat) -> Self {
        use super::kinds::ApiFormat;
        match format {
            ApiFormat::Anthropic => Self::Anthropic,
            ApiFormat::OpenaiChat | ApiFormat::OpenaiResponses => Self::OpenAi,
            ApiFormat::GeminiNative => Self::Gemini,
        }
    }

    fn table(self) -> &'static Table {
        match self {
            Family::Anthropic => &ANTHROPIC,
            Family::OpenAi => &OPENAI,
            Family::Gemini => &GEMINI,
        }
    }
}

struct Table {
    /// Characters per token of ASCII prose / code.
    ascii_chars_per_token: f64,
    /// Tokens per CJK character (Han, Kana, Hangul).
    cjk_tokens_per_char: f64,
    /// Tokens per other non-ASCII character (accented Latin, Cyrillic, …).
    other_tokens_per_char: f64,
    /// Fixed tokens per request (framing).
    per_request: f64,
    /// Fixed tokens per message (role markers).
    per_message: f64,
    /// Fixed tokens per tool definition.
    per_tool: f64,
    /// Tokens per image without known dimensions.
    per_image: f64,
    /// Tokens per document (PDF) block.
    per_document: f64,
}

const ANTHROPIC: Table = Table {
    ascii_chars_per_token: 3.5,
    cjk_tokens_per_char: 1.2,
    other_tokens_per_char: 0.6,
    per_request: 7.0,
    per_message: 4.0,
    per_tool: 12.0,
    per_image: 1600.0,
    per_document: 3000.0,
};

const OPENAI: Table = Table {
    ascii_chars_per_token: 4.0,
    cjk_tokens_per_char: 0.9,
    other_tokens_per_char: 0.5,
    per_request: 3.0,
    per_message: 3.0,
    per_tool: 10.0,
    per_image: 765.0,
    per_document: 3000.0,
};

const GEMINI: Table = Table {
    ascii_chars_per_token: 4.0,
    cjk_tokens_per_char: 0.8,
    other_tokens_per_char: 0.5,
    per_request: 2.0,
    per_message: 3.0,
    per_tool: 10.0,
    per_image: 258.0,
    per_document: 3000.0,
};

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // Hiragana, Katakana
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xAC00..=0xD7AF // Hangul syllables
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0xFF00..=0xFFEF // Half/full-width forms
        | 0x20000..=0x2FFFF)
}

struct Counter<'a> {
    table: &'a Table,
    ascii: usize,
    cjk: usize,
    other: usize,
    fixed: f64,
}

impl Counter<'_> {
    fn text(&mut self, text: &str) {
        for c in text.chars() {
            if c.is_ascii() {
                self.ascii += 1;
            } else if is_cjk(c) {
                self.cjk += 1;
            } else {
                self.other += 1;
            }
        }
    }

    fn json(&mut self, value: &Value) {
        match value {
            Value::String(s) => self.text(s),
            Value::Null => {}
            other => self.text(&other.to_string()),
        }
    }

    /// One content block or a content string.
    fn content(&mut self, content: &Value) {
        match content {
            Value::String(s) => self.text(s),
            Value::Array(blocks) => blocks.iter().for_each(|b| self.block(b)),
            Value::Null => {}
            other => self.json(other),
        }
    }

    fn block(&mut self, block: &Value) {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => self.json(block.get("text").unwrap_or(&Value::Null)),
            Some("thinking") => self.json(block.get("thinking").unwrap_or(&Value::Null)),
            Some("redacted_thinking") => {}
            Some("image") => self.fixed += self.table.per_image,
            Some("document") => match block.pointer("/source/type").and_then(Value::as_str) {
                Some("text") => self.json(block.pointer("/source/data").unwrap_or(&Value::Null)),
                _ => self.fixed += self.table.per_document,
            },
            Some("tool_use") | Some("server_tool_use") => {
                self.json(block.get("name").unwrap_or(&Value::Null));
                self.json(block.get("input").unwrap_or(&Value::Null));
                self.fixed += 4.0;
            }
            Some("tool_result") => {
                self.content(block.get("content").unwrap_or(&Value::Null));
                self.fixed += 4.0;
            }
            Some(_) | None => self.json(block),
        }
    }

    fn total(&self) -> u64 {
        let t = self.table;
        let tokens = self.ascii as f64 / t.ascii_chars_per_token
            + self.cjk as f64 * t.cjk_tokens_per_char
            + self.other as f64 * t.other_tokens_per_char
            + self.fixed;
        tokens.round().max(1.0) as u64
    }
}

/// Estimated input tokens of an Anthropic Messages request
/// (`model`, `system`, `messages`, `tools`, …) for `family`.
pub fn estimate_input_tokens(request: &Value, family: Family) -> u64 {
    let table = family.table();
    let mut counter = Counter {
        table,
        ascii: 0,
        cjk: 0,
        other: 0,
        fixed: table.per_request,
    };
    if let Some(system) = request.get("system") {
        counter.content(system);
        counter.fixed += table.per_message;
    }
    if let Some(messages) = request.get("messages").and_then(Value::as_array) {
        for message in messages {
            counter.fixed += table.per_message;
            counter.content(message.get("content").unwrap_or(&Value::Null));
        }
    }
    if let Some(tools) = request.get("tools").and_then(Value::as_array) {
        for tool in tools {
            counter.fixed += table.per_tool;
            counter.json(tool.get("name").unwrap_or(&Value::Null));
            counter.json(tool.get("description").unwrap_or(&Value::Null));
            if let Some(schema) = tool.get("input_schema") {
                counter.json(schema);
            }
        }
    }
    counter.total()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn model_families() {
        assert_eq!(model_family("claude-sonnet-4-5-20250929"), "claude-sonnet");
        assert_eq!(model_family("gpt-4o"), "gpt");
        assert_eq!(model_family("vendor/gemini-2.5-pro"), "gemini");
        assert_eq!(model_family("4o"), "4o");
    }

    /// CCS-1312 AC: after 20 requests whose input is 1.37 x the raw estimate
    /// (with ±3 % noise), replaying requests of other sizes is within 5 %.
    #[test]
    fn calibrated_estimate_replays_within_five_percent() {
        let cal = Calibration::default();
        let truth = 1.37;
        for i in 0..20u64 {
            let raw = 200 + i * 137;
            let noise = 1.0 + 0.03 * if i % 2 == 0 { 1.0 } else { -1.0 };
            let actual = (raw as f64 * truth * noise).round() as u64;
            if i + 1 < u64::from(MIN_CALIBRATION_SAMPLES) {
                assert!(cal.calibrated("claude", "p", "glm-4.6", raw).is_none());
            }
            cal.observe("claude", "p", "glm-4.6", raw, actual);
        }
        for raw in [50u64, 1_000, 12_345, 100_000] {
            let (estimate, ratio) = cal.calibrated("claude", "p", "glm-4.5-air", raw).unwrap();
            let actual = raw as f64 * truth;
            let error = (estimate as f64 - actual).abs() / actual;
            assert!(
                error < 0.05,
                "raw {raw}: {estimate} vs {actual} (ratio {ratio})"
            );
        }
        // Other providers and families stay uncalibrated.
        assert!(cal.ratio("claude", "q", "glm-4.6").is_none());
        assert!(cal.ratio("claude", "p", "claude-sonnet-4").is_none());
    }

    #[test]
    fn short_message_matches_reference_counts() {
        // Calibration points of the tables: a one-line greeting is about 14
        // input tokens with Anthropic framing and 9 prompt tokens with
        // OpenAI chat framing (3 per message + 3 priming).
        let request = json!({"messages": [{"role": "user", "content": "Hello, world"}]});
        assert_eq!(estimate_input_tokens(&request, Family::Anthropic), 14);
        assert_eq!(estimate_input_tokens(&request, Family::OpenAi), 9);
    }

    #[test]
    fn grows_with_content_and_counts_every_part() {
        let base = json!({"messages": [{"role": "user", "content": "hi"}]});
        let full = json!({
            "system": [{"type": "text", "text": "You are terse."}],
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "Look at this"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}}
                ]},
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t1", "name": "read_file", "input": {"path": "/tmp/a.txt"}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": "file body"}
                ]}
            ],
            "tools": [{"name": "read_file", "description": "Read a file", "input_schema": {"type": "object", "properties": {"path": {"type": "string"}}}}]
        });
        let small = estimate_input_tokens(&base, Family::Anthropic);
        let large = estimate_input_tokens(&full, Family::Anthropic);
        assert!(large > small + 1600, "{small} {large}");
        // The image dominates: Gemini charges far fewer tokens per image.
        assert!(estimate_input_tokens(&full, Family::Gemini) < large);
    }

    #[test]
    fn cjk_text_counts_per_character() {
        let text = "你好世界".repeat(25); // 100 CJK characters
        let request = json!({"messages": [{"role": "user", "content": text}]});
        let anthropic = estimate_input_tokens(&request, Family::Anthropic);
        assert!((115..=135).contains(&anthropic), "{anthropic}");
        let english = json!({"messages": [{"role": "user", "content": "word ".repeat(100)}]});
        // 500 ASCII characters ≈ 143 tokens + framing.
        let english = estimate_input_tokens(&english, Family::Anthropic);
        assert!((140..=160).contains(&english), "{english}");
    }

    #[test]
    fn family_follows_api_format() {
        use crate::proxy::kinds::ApiFormat;
        assert_eq!(
            Family::for_api_format(ApiFormat::Anthropic),
            Family::Anthropic
        );
        assert_eq!(
            Family::for_api_format(ApiFormat::OpenaiChat),
            Family::OpenAi
        );
        assert_eq!(
            Family::for_api_format(ApiFormat::OpenaiResponses),
            Family::OpenAi
        );
        assert_eq!(
            Family::for_api_format(ApiFormat::GeminiNative),
            Family::Gemini
        );
    }
}

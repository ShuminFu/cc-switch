//! Local prompt-size estimate (RT-03, RT-04).
//!
//! No tokenizer ships with the app, so the estimate is a character heuristic
//! that is close for English and code and errs high for CJK text: ASCII
//! counts ¼ token per character, CJK and other wide scripts one token per
//! character, any other non-ASCII character ½ token. Images and documents
//! sent inline count a flat 1,600 tokens each instead of their base64 data.
//! Only the prompt fields are counted (`system`, `messages`, `tools`, and
//! their Responses / Gemini equivalents), plus a small overhead per message.

use serde_json::Value;

/// Prompt fields of the Anthropic, OpenAI (Chat and Responses) and Gemini
/// request formats.
const PROMPT_FIELDS: &[&str] = &[
    "system",
    "messages",
    "tools",
    "tool_choice",
    "input",
    "instructions",
    "contents",
    "systemInstruction",
    "system_instruction",
];

/// Tokens charged for one inline image or document.
const MEDIA_TOKENS: u64 = 1_600;

/// Overhead per message / content item (role markers, separators).
const PER_MESSAGE: u64 = 4;

fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x2E80..=0xA4CF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFD)
}

/// Quarter-tokens of one string.
fn quarter_tokens(s: &str) -> u64 {
    if s.is_ascii() {
        return s.len() as u64;
    }
    s.chars()
        .map(|c| {
            if c.is_ascii() {
                1
            } else if is_wide(c) {
                4
            } else {
                2
            }
        })
        .sum()
}

/// An inline media block (`{"type":"base64","data":…}`, Gemini
/// `inlineData`, OpenAI `data:` image URLs).
fn is_inline_media(map: &serde_json::Map<String, Value>) -> bool {
    (map.get("type").and_then(Value::as_str) == Some("base64") && map.contains_key("data"))
        || (map.contains_key("mimeType") && map.contains_key("data"))
}

fn walk(value: &Value, quarters: &mut u64, media: &mut u64, items: &mut u64) {
    match value {
        Value::String(s) => {
            if s.starts_with("data:") && s.contains(";base64,") {
                *media += 1;
            } else {
                *quarters += quarter_tokens(s);
            }
        }
        Value::Array(list) => {
            *items += list.len() as u64;
            for v in list {
                walk(v, quarters, media, items);
            }
        }
        Value::Object(map) => {
            if is_inline_media(map) {
                *media += 1;
                return;
            }
            for (k, v) in map {
                // Keys of tool schemas are part of the prompt; the type tags
                // of content blocks are not worth counting separately.
                *quarters += k.len() as u64;
                walk(v, quarters, media, items);
            }
        }
        Value::Number(n) => *quarters += n.to_string().len() as u64,
        _ => {}
    }
}

/// Estimated input tokens of a request body.
pub fn estimate_input_tokens(body: &Value) -> u64 {
    let (mut quarters, mut media, mut items) = (0u64, 0u64, 0u64);
    for field in PROMPT_FIELDS {
        if let Some(v) = body.get(*field) {
            walk(v, &mut quarters, &mut media, &mut items);
        }
    }
    quarters.div_ceil(4) + media * MEDIA_TOKENS + items * PER_MESSAGE
}

/// A cheap upper bound of [`estimate_input_tokens`] (string lengths are
/// read, not scanned): when it is below a window, the request fits.
pub fn upper_bound_tokens(body: &Value) -> u64 {
    fn bound(v: &Value) -> u64 {
        match v {
            Value::String(s) if s.starts_with("data:") => (s.len() as u64).max(MEDIA_TOKENS),
            Value::String(s) => s.len() as u64,
            Value::Array(list) => list.iter().map(|v| bound(v) + PER_MESSAGE).sum(),
            Value::Object(map) => {
                map.iter()
                    .map(|(k, v)| k.len() as u64 + bound(v))
                    .sum::<u64>()
                    + MEDIA_TOKENS
            }
            Value::Number(_) => 24,
            _ => 0,
        }
    }
    PROMPT_FIELDS
        .iter()
        .filter_map(|f| body.get(*f))
        .map(bound)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn english_cjk_and_media_are_weighted() {
        let english = json!({"messages": [{"role": "user", "content": "a".repeat(4000)}]});
        let n = estimate_input_tokens(&english);
        assert!((1000..1100).contains(&n), "{n}");
        let cjk = json!({"messages": [{"role": "user", "content": "中".repeat(1000)}]});
        let n = estimate_input_tokens(&cjk);
        assert!((1000..1100).contains(&n), "{n}");
        let image = json!({"messages": [{"role": "user", "content": [
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "A".repeat(500_000)}}
        ]}]});
        let n = estimate_input_tokens(&image);
        assert!((1600..1700).contains(&n), "{n}");
        // Non-prompt fields are not counted.
        let meta =
            json!({"model": "x".repeat(10_000), "metadata": {"user_id": "y".repeat(10_000)}});
        assert_eq!(estimate_input_tokens(&meta), 0);
    }

    #[test]
    fn upper_bound_is_never_below_the_estimate() {
        for body in [
            json!({"system": "s", "messages": [{"role": "user", "content": "é中a".repeat(100)}]}),
            json!({"input": [{"role": "user", "content": [{"type": "input_text", "text": "hello"}]}], "tools": [{"name": "t", "parameters": {"type": "object"}}]}),
            json!({"contents": [{"parts": [{"text": "x"}, {"inlineData": {"mimeType": "image/png", "data": "AAAA"}}]}]}),
        ] {
            assert!(
                upper_bound_tokens(&body) >= estimate_input_tokens(&body),
                "{body}"
            );
        }
    }
}

//! Redaction helpers for proxy logs (SEC-09).
//!
//! Users attach logs to bug reports, so request/response bodies and URLs must
//! never carry credentials into the log file.

use serde_json::Value;

/// Maximum number of characters of a body that is logged.
pub const MAX_LOGGED_BODY_CHARS: usize = 2048;

const MASK: &str = "***";

fn is_secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    // Token *counts* (`max_tokens`, `input_tokens`, `budget_tokens`) are not
    // credentials; masking them made captured requests unusable (PX-03/04).
    if k.ends_with("tokens") {
        return false;
    }
    k.contains("key")
        || k.contains("token")
        || k.contains("secret")
        || k.contains("password")
        || k == "authorization"
        || k.contains("credential")
}

/// Return a copy of `value` with every secret-looking field masked.
pub fn redact_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    if is_secret_key(k) && (v.is_string() || v.is_number()) {
                        (k.clone(), Value::String(MASK.to_string()))
                    } else {
                        (k.clone(), redact_json(v))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_json).collect()),
        other => other.clone(),
    }
}

fn truncate(text: &str) -> String {
    let total = text.chars().count();
    if total <= MAX_LOGGED_BODY_CHARS {
        return text.to_string();
    }
    let head: String = text.chars().take(MAX_LOGGED_BODY_CHARS).collect();
    format!("{head}…(truncated, {total} chars)")
}

/// Redact and truncate a JSON value for logging.
pub fn loggable_json(value: &Value) -> String {
    truncate(&redact_json(value).to_string())
}

/// Redact and truncate a raw body for logging (JSON bodies are redacted field
/// by field; anything else is only truncated).
pub fn loggable_body(bytes: &[u8]) -> String {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => loggable_json(&value),
        Err(_) => truncate(&String::from_utf8_lossy(bytes)),
    }
}

/// Mask credential query parameters (e.g. Gemini `?key=`) in a URL.
pub fn redact_url(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_string();
    };
    let redacted: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((k, _)) if is_secret_key(k) => format!("{k}={MASK}"),
            _ => pair.to_string(),
        })
        .collect();
    format!("{base}?{}", redacted.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn masks_nested_secret_fields() {
        let v = json!({
            "model": "m",
            "api_key": "sk-123",
            "nested": {"Authorization": "Bearer x", "keep": "ok"},
            "list": [{"access_token": "t"}],
            "max_tokens": 10
        });
        let r = redact_json(&v);
        assert_eq!(r["api_key"], "***");
        assert_eq!(r["nested"]["Authorization"], "***");
        assert_eq!(r["nested"]["keep"], "ok");
        assert_eq!(r["list"][0]["access_token"], "***");
        assert_eq!(r["model"], "m");
        // token counts are not secrets (PX-03 captured requests stay replayable)
        assert_eq!(r["max_tokens"], 10);
        assert!(!loggable_json(&v).contains("sk-123"));
    }

    #[test]
    fn truncates_long_bodies() {
        let long = "x".repeat(MAX_LOGGED_BODY_CHARS * 2);
        let out = loggable_body(long.as_bytes());
        assert!(out.contains("truncated"));
        assert!(out.chars().count() < MAX_LOGGED_BODY_CHARS + 64);
    }

    #[test]
    fn redacts_key_query_param() {
        assert_eq!(
            redact_url("https://h/v1beta/models/m:generate?alt=sse&key=AIza123"),
            "https://h/v1beta/models/m:generate?alt=sse&key=***"
        );
        assert_eq!(redact_url("https://h/v1/messages"), "https://h/v1/messages");
    }
}

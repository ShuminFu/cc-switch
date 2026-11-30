//! 日志脱敏工具（SEC-06）
//!
//! 在把上游响应体、URL 等可能包含密钥 / 对话内容的数据写入日志前调用，
//! 统一完成「截断 + 密钥掩码」。
#![allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)

use once_cell::sync::Lazy;
use regex::Regex;

/// 日志中单条 body 的最大保留字节数
pub const MAX_LOGGED_BODY_BYTES: usize = 2048;

static SECRET_PATTERNS: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    vec![
        // OpenAI / Anthropic / 常见 sk- 前缀密钥
        (
            Regex::new(r"sk-[A-Za-z0-9_\-]{8,}").expect("valid regex"),
            "sk-***",
        ),
        // Bearer token
        (
            Regex::new(r"(?i)(bearer\s+)[A-Za-z0-9_\-\.=:+/]{8,}").expect("valid regex"),
            "${1}***",
        ),
        // JSON 字段："api_key": "..." / "apiKey" / "x-api-key" / "token" / "secret" / "password"
        (
            Regex::new(
                r#"(?i)("(?:api[_-]?key|x-api-key|access[_-]?token|refresh[_-]?token|auth[_-]?token|token|secret|password|authorization)"\s*:\s*")[^"]*(")"#,
            )
            .expect("valid regex"),
            "${1}***${2}",
        ),
        // URL query：?apiKey=... / &key=... / &token=...
        (
            Regex::new(r"(?i)([?&](?:api[_-]?key|key|token|access_token|secret|password)=)[^&\s#]+")
                .expect("valid regex"),
            "${1}***",
        ),
        // Google API key
        (
            Regex::new(r"AIza[0-9A-Za-z_\-]{20,}").expect("valid regex"),
            "AIza***",
        ),
    ]
});

/// 掩码字符串中所有已知格式的密钥
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for (re, replacement) in SECRET_PATTERNS.iter() {
        if re.is_match(&out) {
            out = re.replace_all(&out, *replacement).into_owned();
        }
    }
    out
}

/// 截断到 `max_bytes`（按字符边界）后再掩码，并在截断时附带原始长度
pub fn redact_for_log_with_limit(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return redact_secrets(input);
    }
    let mut cut = max_bytes;
    while cut > 0 && !input.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(
        "{}…[truncated, {} bytes total]",
        redact_secrets(&input[..cut]),
        input.len()
    )
}

/// 默认上限的日志脱敏
pub fn redact_for_log(input: &str) -> String {
    redact_for_log_with_limit(input, MAX_LOGGED_BODY_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_common_secret_shapes() {
        let s = r#"{"api_key":"abc123secret","x":"sk-ant-api03-ABCDEFGHIJKLMN"} Bearer eyJhbGciOiJIUzI1NiJ9.x ?apiKey=zzz&ok=1 AIzaSyA1234567890abcdefghijk"#;
        let r = redact_secrets(s);
        assert!(!r.contains("abc123secret"));
        assert!(!r.contains("ABCDEFGHIJKLMN"));
        assert!(!r.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!r.contains("zzz"));
        assert!(!r.contains("AIzaSyA1234567890"));
        assert!(r.contains("ok=1"));
    }

    #[test]
    fn truncates_long_bodies_on_char_boundary() {
        let body = "汉".repeat(2000);
        let r = redact_for_log_with_limit(&body, 100);
        assert!(r.contains("truncated"));
        assert!(r.len() < 200);
    }

    #[test]
    fn short_body_untouched_except_secrets() {
        assert_eq!(redact_for_log("hello"), "hello");
    }
}

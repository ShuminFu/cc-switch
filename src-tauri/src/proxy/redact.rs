//! Helpers that strip secrets from values before they are logged.

/// Query parameters whose values are credentials.
const SECRET_QUERY_KEYS: &[&str] = &[
    "key",
    "api_key",
    "apikey",
    "api-key",
    "token",
    "access_token",
    "refresh_token",
    "auth",
    "authorization",
    "secret",
    "client_secret",
    "sig",
    "signature",
];

/// Header names whose values are credentials.
#[allow(dead_code)] // consumed by the request inspector
const SECRET_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "x-api-key",
    "x-goog-api-key",
    "api-key",
    "cookie",
    "set-cookie",
];

/// Maximum body characters written to logs.
pub const MAX_LOGGED_BODY_CHARS: usize = 2048;

/// Returns `url` with userinfo and credential query values replaced by `***`.
pub fn redact_url(url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url) else {
        // Not a URL we can parse: redact anything that looks like a query.
        return match url.split_once('?') {
            Some((base, _)) => format!("{base}?***"),
            None => url.to_string(),
        };
    };
    if !parsed.username().is_empty() {
        let _ = parsed.set_username("***");
    }
    if parsed.password().is_some() {
        let _ = parsed.set_password(Some("***"));
    }
    if parsed.query().is_some() {
        let pairs: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| {
                let secret = SECRET_QUERY_KEYS.iter().any(|s| k.eq_ignore_ascii_case(s));
                (
                    k.into_owned(),
                    if secret {
                        "***".to_string()
                    } else {
                        v.into_owned()
                    },
                )
            })
            .collect();
        parsed.query_pairs_mut().clear().extend_pairs(pairs);
    }
    parsed.to_string()
}

/// True if a header's value must not be logged.
#[allow(dead_code)]
pub fn is_secret_header(name: &str) -> bool {
    SECRET_HEADERS.iter().any(|h| name.eq_ignore_ascii_case(h))
}

/// Returns a header value safe to log.
#[allow(dead_code)]
pub fn redact_header_value(name: &str, value: &str) -> String {
    if is_secret_header(name) {
        "***".to_string()
    } else {
        value.to_string()
    }
}

/// Truncates a body for logging, appending the omitted length.
pub fn truncate_body(body: &str) -> String {
    truncate_body_to(body, MAX_LOGGED_BODY_CHARS)
}

pub fn truncate_body_to(body: &str, max_chars: usize) -> String {
    let total = body.chars().count();
    if total <= max_chars {
        return body.to_string();
    }
    let head: String = body.chars().take(max_chars).collect();
    format!("{head}…[truncated {} chars]", total - max_chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_gemini_key_and_userinfo() {
        let out = redact_url(
            "https://user:pass@generativelanguage.googleapis.com/v1beta/models/x:generateContent?alt=sse&key=AIzaSECRET",
        );
        assert!(!out.contains("AIzaSECRET"), "{out}");
        assert!(!out.contains("pass"), "{out}");
        assert!(out.contains("alt=sse"), "{out}");
    }

    #[test]
    fn leaves_plain_urls_untouched() {
        assert_eq!(
            redact_url("https://api.anthropic.com/v1/messages"),
            "https://api.anthropic.com/v1/messages"
        );
    }

    #[test]
    fn header_redaction() {
        assert_eq!(redact_header_value("Authorization", "Bearer x"), "***");
        assert_eq!(redact_header_value("content-type", "json"), "json");
    }

    #[test]
    fn truncation() {
        assert_eq!(truncate_body_to("abc", 5), "abc");
        assert_eq!(truncate_body_to("abcdef", 3), "abc…[truncated 3 chars]");
        // multibyte safe
        assert_eq!(truncate_body_to("你好世界", 2), "你好…[truncated 2 chars]");
    }
}

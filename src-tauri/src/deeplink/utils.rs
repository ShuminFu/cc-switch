//! Deep link utility functions
//!
//! Common helpers for URL validation, Base64 decoding, etc.

use crate::error::AppError;
use base64::prelude::*;
use url::Url;

/// Validate that a string is a valid HTTP(S) URL
pub fn validate_url(url_str: &str, field_name: &str) -> Result<(), AppError> {
    let url = Url::parse(url_str)
        .map_err(|e| AppError::InvalidInput(format!("Invalid URL for '{field_name}': {e}")))?;

    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(AppError::InvalidInput(format!(
            "Invalid URL scheme for '{field_name}': must be http or https, got '{scheme}'"
        )));
    }

    Ok(())
}

/// Decode a Base64 parameter from deep link URL
///
/// This function handles common issues with Base64 in URLs:
/// - `+` being decoded as space
/// - Missing padding `=`
/// - Both standard and URL-safe Base64 variants
pub fn decode_base64_param(field: &str, raw: &str) -> Result<Vec<u8>, AppError> {
    let mut candidates: Vec<String> = Vec::new();
    // Keep spaces (to restore `+`), but remove newlines
    let trimmed = raw.trim_matches(|c| c == '\r' || c == '\n');

    // First try restoring spaces to "+"
    if trimmed.contains(' ') {
        let replaced = trimmed.replace(' ', "+");
        if !replaced.is_empty() && !candidates.contains(&replaced) {
            candidates.push(replaced);
        }
    }

    // Original value
    if !trimmed.is_empty() && !candidates.contains(&trimmed.to_string()) {
        candidates.push(trimmed.to_string());
    }

    // Add padding variants
    let existing = candidates.clone();
    for candidate in existing {
        let mut padded = candidate.clone();
        let remainder = padded.len() % 4;
        if remainder != 0 {
            padded.extend(std::iter::repeat_n('=', 4 - remainder));
        }
        if !candidates.contains(&padded) {
            candidates.push(padded);
        }
    }

    let mut last_error: Option<String> = None;
    for candidate in candidates {
        for engine in [
            &BASE64_STANDARD,
            &BASE64_STANDARD_NO_PAD,
            &BASE64_URL_SAFE,
            &BASE64_URL_SAFE_NO_PAD,
        ] {
            match engine.decode(&candidate) {
                Ok(bytes) => return Ok(bytes),
                Err(err) => last_error = Some(err.to_string()),
            }
        }
    }

    Err(AppError::InvalidInput(format!(
        "{field} 参数 Base64 解码失败：{}。请确认链接参数已用 Base64 编码并经过 URL 转义（尤其是将 '+' 编码为 %2B，或使用 URL-safe Base64）。",
        last_error.unwrap_or_else(|| "未知错误".to_string())
    )))
}

/// Infer homepage URL from API endpoint
///
/// Examples:
/// - https://api.anthropic.com/v1 → https://anthropic.com
/// - https://api.openai.com/v1 → https://openai.com
/// - https://api-test.company.com/v1 → https://company.com
pub fn infer_homepage_from_endpoint(endpoint: &str) -> Option<String> {
    let url = Url::parse(endpoint).ok()?;
    let host = url.host_str()?;

    // Remove common API prefixes
    let clean_host = host
        .strip_prefix("api.")
        .or_else(|| host.strip_prefix("api-"))
        .unwrap_or(host);

    Some(format!("https://{clean_host}"))
}

/// Redact a deep-link URL for logging.
///
/// Deep links carry secrets (`apiKey`, `usageApiKey`, base64 configs, ...), so a
/// raw URL must never reach a log line. The output keeps only
/// `scheme://host/path` plus the sorted, de-duplicated query **keys**
/// (`?[keys:a,b]`). A URL that does not parse keeps everything before `?`/`#`
/// and replaces the query with `?[redacted]`.
pub(crate) fn redact_url_for_log(url_str: &str) -> String {
    match Url::parse(url_str) {
        Ok(url) => {
            let mut output = format!("{}://", url.scheme());
            if let Some(host) = url.host_str() {
                output.push_str(host);
            }
            output.push_str(url.path());

            let mut keys: Vec<String> = url.query_pairs().map(|(k, _)| k.to_string()).collect();
            keys.sort();
            keys.dedup();

            if !keys.is_empty() {
                output.push_str("?[keys:");
                output.push_str(&keys.join(","));
                output.push(']');
            }

            output
        }
        Err(_) => {
            let base = url_str.split('#').next().unwrap_or(url_str);
            match base.split_once('?') {
                Some((prefix, _)) => format!("{prefix}?[redacted]"),
                None => base.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod redact_tests {
    use super::redact_url_for_log;

    #[test]
    fn redact_keeps_scheme_host_path_and_query_keys_only() {
        let out = redact_url_for_log("ccswitch://v1/import?resource=provider&apiKey=sk-secret");
        assert_eq!(out, "ccswitch://v1/import?[keys:apiKey,resource]");
        assert!(out.contains("apiKey"));
        assert!(out.contains("resource"));
        assert!(!out.contains("sk-secret"));
        assert!(!out.contains("provider"));
    }

    #[test]
    fn redact_dedups_and_sorts_keys() {
        let out = redact_url_for_log(
            "ccswitch://v1/import?name=a&apiKey=k1&apiKey=k2&config=Zm9v&name=b#frag-secret",
        );
        assert_eq!(out, "ccswitch://v1/import?[keys:apiKey,config,name]");
        assert!(!out.contains("k1"));
        assert!(!out.contains("frag-secret"));
    }

    #[test]
    fn redact_unparseable_url_strips_query_and_fragment() {
        // No scheme: `Url::parse` fails, so the fallback path is used.
        let out = redact_url_for_log("not a url?apiKey=sk-secret#frag");
        assert_eq!(out, "not a url?[redacted]");
        assert!(!out.contains("sk-secret"));

        let out = redact_url_for_log("not a url#apiKey=sk-secret");
        assert_eq!(out, "not a url");
        assert!(!out.contains("sk-secret"));
    }

    #[test]
    fn redact_url_without_query_is_unchanged() {
        assert_eq!(
            redact_url_for_log("ccswitch://v1/import"),
            "ccswitch://v1/import"
        );
        assert_eq!(
            redact_url_for_log("https://example.com/path"),
            "https://example.com/path"
        );
    }

    #[test]
    fn redact_empty_query_has_no_keys_section() {
        assert_eq!(
            redact_url_for_log("ccswitch://v1/import?"),
            "ccswitch://v1/import"
        );
    }
}

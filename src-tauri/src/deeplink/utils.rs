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

/// Maximum decoded size of a base64 deep-link parameter (SESS-33).
pub const MAX_DECODED_PARAM_BYTES: usize = 256 * 1024;

/// Decode a Base64 parameter from deep link URL
///
/// One tolerant normalisation pass, then a single decode (SESS-33):
/// - `+` that URL decoding turned into a space is restored
/// - URL-safe `-`/`_` are mapped to the standard alphabet
/// - missing `=` padding is added
///
/// Payloads that would decode to more than [`MAX_DECODED_PARAM_BYTES`] are
/// rejected before decoding.
pub fn decode_base64_param(field: &str, raw: &str) -> Result<Vec<u8>, AppError> {
    let mut normalized: String = raw
        .trim_matches(|c| c == '\r' || c == '\n')
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .map(|c| match c {
            ' ' => '+',
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let trimmed_len = normalized.trim_end_matches('=').len();
    normalized.truncate(trimmed_len);
    if normalized.len() / 4 * 3 > MAX_DECODED_PARAM_BYTES {
        return Err(AppError::InvalidInput(format!(
            "{field} parameter is too large (max {MAX_DECODED_PARAM_BYTES} bytes decoded)"
        )));
    }
    let remainder = normalized.len() % 4;
    if remainder != 0 {
        normalized.extend(std::iter::repeat_n('=', 4 - remainder));
    }

    BASE64_STANDARD.decode(normalized.as_bytes()).map_err(|err| {
        AppError::InvalidInput(format!(
            "{field} 参数 Base64 解码失败：{err}。请确认链接参数已用 Base64 编码并经过 URL 转义（尤其是将 '+' 编码为 %2B，或使用 URL-safe Base64）。"
        ))
    })
}

/// Marker of a provider-vault placeholder (`cc-switch-secret:v1:...`), any
/// version.
const VAULT_PLACEHOLDER_MARK: &str = "cc-switch-secret:";

fn has_vault_mark(text: &str) -> bool {
    text.to_ascii_lowercase().contains(VAULT_PLACEHOLDER_MARK)
}

/// True when any string (key or value) in `value` holds a vault placeholder.
pub(crate) fn value_has_vault_placeholder(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(s) => has_vault_mark(s),
        serde_json::Value::Object(map) => map
            .iter()
            .any(|(k, v)| has_vault_mark(k) || value_has_vault_placeholder(v)),
        serde_json::Value::Array(items) => items.iter().any(value_has_vault_placeholder),
        _ => false,
    }
}

/// True when `text`, read as plain text, JSON or TOML (whose escapes could
/// hide the marker from a plain search), holds a vault placeholder.
pub(crate) fn text_has_vault_placeholder(text: &str) -> bool {
    if has_vault_mark(text) {
        return true;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
        return value_has_vault_placeholder(&value);
    }
    if let Ok(table) = toml::from_str::<toml::Table>(text) {
        if let Ok(value) = serde_json::to_value(table) {
            return value_has_vault_placeholder(&value);
        }
    }
    false
}

/// CCS-033: a deep link must never carry a provider-vault placeholder. One
/// naming another provider's keychain entry (`apiKey=cc-switch-secret:v1:
/// claude/default/...`) would put that provider's real key next to the link's
/// endpoint once the imported provider is used.
pub(crate) fn vault_placeholder_error(field: &str) -> AppError {
    AppError::localized(
        "deeplink.vault_placeholder",
        format!(
            "深链接的 {field} 包含 CC Switch 钥匙串占位符（cc-switch-secret:），已拒绝导入。请向链接作者索取真实的配置。"
        ),
        format!(
            "The deep link's {field} contains a CC Switch keychain placeholder (cc-switch-secret:), so it was rejected. Ask the link's author for the real configuration."
        ),
    )
}

/// Reject query parameters that carry a vault placeholder, as plain text or
/// inside a base64 payload (config, MCP servers, usage script, content).
pub(crate) fn reject_vault_placeholders(
    params: &std::collections::HashMap<String, String>,
) -> Result<(), AppError> {
    for (key, raw) in params {
        if text_has_vault_placeholder(raw) {
            return Err(vault_placeholder_error(key));
        }
        if let Ok(bytes) = decode_base64_param(key, raw) {
            if let Ok(text) = String::from_utf8(bytes) {
                if text_has_vault_placeholder(&text) {
                    return Err(vault_placeholder_error(key));
                }
            }
        }
    }
    Ok(())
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

//! Provider Adapter Trait
//!
//! 定义供应商适配器的统一接口，抽象不同上游供应商的处理逻辑。

use super::auth::AuthInfo;
use crate::provider::Provider;
use crate::proxy::error::ProxyError;
use serde_json::Value;

/// 供应商适配器 Trait
///
/// 所有供应商适配器都需要实现此 trait，提供统一的接口来处理：
/// - URL 构建
/// - 认证信息提取和头部注入
/// - 请求/响应格式转换（可选）
pub trait ProviderAdapter: Send + Sync {
    /// 适配器名称（用于日志和调试）
    fn name(&self) -> &'static str;

    /// 从 Provider 配置中提取 base_url
    fn extract_base_url(&self, provider: &Provider) -> Result<String, ProxyError>;

    /// 从 Provider 配置中提取认证信息
    fn extract_auth(&self, provider: &Provider) -> Option<AuthInfo>;

    /// 构建请求 URL
    fn build_url(&self, base_url: &str, endpoint: &str) -> String;

    /// Return auth headers as `(name, value)` pairs.
    ///
    /// The forwarder inserts these at the position of the original auth header
    /// so that header order is preserved.
    ///
    /// Returns `ProxyError::AuthError` when the credential contains characters
    /// that cannot be encoded as an HTTP header value (e.g. control chars,
    /// CR/LF), which would otherwise panic inside `HeaderValue::from_str`.
    fn get_auth_headers(
        &self,
        auth: &AuthInfo,
    ) -> Result<Vec<(http::HeaderName, http::HeaderValue)>, ProxyError>;

    /// 是否需要格式转换
    fn needs_transform(&self, _provider: &Provider) -> bool {
        false
    }

    /// 转换请求体
    fn transform_request(&self, body: Value, _provider: &Provider) -> Result<Value, ProxyError> {
        Ok(body)
    }

    // Responses are converted by `super::bridge::Bridge` (PROV-21), not by the
    // adapter: the adapter only knows the provider, not the client protocol.
}

/// Build an HTTP `HeaderValue` from a credential / token string.
///
/// Returns `ProxyError::AuthError` when the string contains characters that
/// cannot live in an HTTP header value (control bytes, CR/LF, non-ASCII).
/// Adapters call this for every header value derived from user-pasted
/// material so a malformed key surfaces as a 401 instead of panicking
/// the worker via `HeaderValue::from_str(...).unwrap()`.
///
/// The value is marked sensitive (CCS-042), so `Debug` prints `Sensitive`
/// instead of the credential and HTTP/2 never adds it to the HPACK table.
pub fn auth_header_value(s: &str) -> Result<http::HeaderValue, ProxyError> {
    let mut value = http::HeaderValue::from_str(s)
        .map_err(|e| ProxyError::AuthError(format!("invalid auth header value: {e}")))?;
    value.set_sensitive(true);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::providers::auth::AuthStrategy;

    const KEY: &str = "sk-test-secret-key-0123456789";
    const TOKEN: &str = "ya29.oauth-access-token-0123456789";

    /// Every credential-bearing header any adapter returns, for every auth
    /// strategy, is marked sensitive, and `{:?}` of it and of the AuthInfo
    /// never shows the key.
    #[test]
    fn auth_headers_are_sensitive_for_every_strategy() {
        let adapters: Vec<(&str, Box<dyn ProviderAdapter>)> = vec![
            (
                "claude",
                Box::new(super::super::claude::ClaudeAdapter::new()),
            ),
            ("codex", Box::new(super::super::codex::CodexAdapter::new())),
            (
                "gemini",
                Box::new(super::super::gemini::GeminiAdapter::new()),
            ),
        ];
        let strategies = [
            AuthStrategy::Anthropic,
            AuthStrategy::ClaudeAuth,
            AuthStrategy::Bearer,
            AuthStrategy::Google,
            AuthStrategy::GoogleOAuth,
            AuthStrategy::GitHubCopilot,
            AuthStrategy::CodexOAuth,
            AuthStrategy::XaiOAuth,
        ];
        for (name, adapter) in &adapters {
            for strategy in strategies {
                let mut auth = AuthInfo::new(KEY.to_string(), strategy);
                if strategy == AuthStrategy::GoogleOAuth {
                    auth.access_token = Some(TOKEN.to_string());
                }
                let headers = adapter.get_auth_headers(&auth).unwrap();
                assert!(!headers.is_empty(), "{name} {strategy:?}");
                for (header, value) in &headers {
                    let bytes = value.as_bytes();
                    let carries_secret = [KEY, TOKEN]
                        .iter()
                        .any(|s| bytes.windows(s.len()).any(|w| w == s.as_bytes()));
                    if carries_secret
                        || matches!(
                            header.as_str(),
                            "authorization" | "x-api-key" | "x-goog-api-key" | "api-key"
                        )
                    {
                        assert!(value.is_sensitive(), "{name} {strategy:?} {header}");
                        assert!(!format!("{value:?}").contains(KEY));
                    }
                }
                let debug = format!("{auth:?}");
                assert!(!debug.contains(KEY) && !debug.contains(TOKEN), "{debug}");
            }
        }
    }
}

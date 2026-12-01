//! 多供应商共存（additive）应用的逐供应商透传（FEAT-09）。
//!
//! OpenCode / OpenClaw / Hermes 在各自的配置里同时保留多个供应商，由用户在应用内
//! 选择供应商与模型。接管时每个供应商条目被改写为
//! `http://<proxy>/<app>/p/<provider_key>`，本模块负责把这样的请求还原为该供应商的
//! 真实上游：基础地址、凭据与协议都取自数据库中该供应商的 `settings_config`
//! （与应用 live 配置中的条目同构）。
//!
//! 协议由各应用自己的字段决定：
//! - OpenCode：`npm`（`@ai-sdk/anthropic` → Anthropic，`@ai-sdk/google` → Google，
//!   其余 AI SDK 包按 OpenAI 兼容处理；Bedrock / Vertex / Azure 不支持）
//! - OpenClaw：`api`（`anthropic-messages` / `openai-completions` / `openai-responses` /
//!   `google-generative-ai`；Bedrock 不支持）
//! - Hermes：`api_mode`（`anthropic_messages` / `chat_completions` / `codex_responses`；
//!   未声明时 Hermes 会按 URL 自动推断，改写 URL 会改变推断结果，因此不支持）

use super::adapter::{auth_header_value, ProviderAdapter};
use super::auth::{AuthInfo, AuthStrategy};
use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::error::ProxyError;
use serde_json::Value;

/// 接管期间写入 live 配置、代替真实密钥的占位符（与其它应用的接管占位符一致）
pub(crate) const ADDITIVE_KEY_PLACEHOLDER: &str = "PROXY_MANAGED";

/// 供应商条目的上游协议
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AdditiveProtocol {
    /// Anthropic Messages：`x-api-key` + `anthropic-version`
    Anthropic,
    /// OpenAI 兼容（Chat Completions / Responses）：`Authorization: Bearer`
    OpenAi,
    /// Google Generative AI：`x-goog-api-key`
    Google,
}

impl AdditiveProtocol {
    fn auth_strategy(self) -> AuthStrategy {
        match self {
            AdditiveProtocol::Anthropic => AuthStrategy::Anthropic,
            AdditiveProtocol::OpenAi => AuthStrategy::Bearer,
            AdditiveProtocol::Google => AuthStrategy::Google,
        }
    }
}

/// 各应用供应商条目中基础地址与密钥字段的位置
pub(crate) fn entry_field_paths(
    app: &AppType,
) -> Option<(&'static [&'static str], &'static [&'static str])> {
    match app {
        AppType::OpenCode => Some((&["options", "baseURL"], &["options", "apiKey"])),
        AppType::OpenClaw => Some((&["baseUrl"], &["apiKey"])),
        AppType::Hermes => Some((&["base_url"], &["api_key"])),
        _ => None,
    }
}

pub(crate) fn get_path<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(value, |cur, key| cur.get(*key))
}

fn get_str<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    get_path(value, path).and_then(Value::as_str)
}

/// 供应商条目的协议；不支持透传的协议返回 `None`
pub(crate) fn protocol_for(app: &AppType, settings: &Value) -> Option<AdditiveProtocol> {
    match app {
        AppType::OpenCode => {
            let npm = settings.get("npm").and_then(Value::as_str)?.trim();
            if npm.is_empty() {
                return None;
            }
            if npm == "@ai-sdk/anthropic" {
                Some(AdditiveProtocol::Anthropic)
            } else if npm == "@ai-sdk/google" {
                Some(AdditiveProtocol::Google)
            } else if ["bedrock", "vertex", "azure"]
                .iter()
                .any(|unsupported| npm.contains(unsupported))
            {
                None
            } else {
                Some(AdditiveProtocol::OpenAi)
            }
        }
        AppType::OpenClaw => match settings.get("api").and_then(Value::as_str)?.trim() {
            "anthropic-messages" => Some(AdditiveProtocol::Anthropic),
            "openai-completions" | "openai-responses" => Some(AdditiveProtocol::OpenAi),
            "google-generative-ai" => Some(AdditiveProtocol::Google),
            _ => None,
        },
        AppType::Hermes => match settings.get("api_mode").and_then(Value::as_str)?.trim() {
            "anthropic_messages" => Some(AdditiveProtocol::Anthropic),
            "chat_completions" | "codex_responses" => Some(AdditiveProtocol::OpenAi),
            _ => None,
        },
        _ => None,
    }
}

/// 条目里显式写出的上游基础地址（必须是 http(s) URL）
pub(crate) fn base_url_for(app: &AppType, settings: &Value) -> Option<String> {
    let (base_path, _) = entry_field_paths(app)?;
    let url = get_str(settings, base_path)?.trim();
    (url.starts_with("http://") || url.starts_with("https://")).then(|| url.to_string())
}

/// 条目里的密钥字段（原样；可能是 `{env:X}` 之类的模板）
pub(crate) fn raw_api_key_for(app: &AppType, settings: &Value) -> Option<String> {
    let (_, key_path) = entry_field_paths(app)?;
    get_str(settings, key_path).map(|s| s.trim().to_string())
}

/// 密钥是否是字面值（而不是由客户端在运行时展开的环境变量 / 文件引用模板）
pub(crate) fn is_literal_secret(key: &str) -> bool {
    !(key.contains("{env:") || key.contains("{file:") || key.contains("${"))
}

/// 透传给上游的真实密钥；空值、占位符与模板都视为没有密钥
pub(crate) fn upstream_api_key_for(app: &AppType, settings: &Value) -> Option<String> {
    raw_api_key_for(app, settings)
        .filter(|key| !key.is_empty() && key != ADDITIVE_KEY_PLACEHOLDER && is_literal_secret(key))
}

/// OpenCode / OpenClaw / Hermes 的逐供应商透传适配器
pub struct AdditiveAdapter {
    app: AppType,
}

impl AdditiveAdapter {
    pub fn new(app: AppType) -> Self {
        Self { app }
    }
}

impl ProviderAdapter for AdditiveAdapter {
    fn name(&self) -> &'static str {
        "Additive"
    }

    fn extract_base_url(&self, provider: &Provider) -> Result<String, ProxyError> {
        base_url_for(&self.app, &provider.settings_config).ok_or_else(|| {
            ProxyError::ConfigError(format!(
                "{} provider '{}' has no explicit http(s) base URL to forward to",
                self.app.as_str(),
                provider.id
            ))
        })
    }

    fn extract_auth(&self, provider: &Provider) -> Option<AuthInfo> {
        let protocol = protocol_for(&self.app, &provider.settings_config)?;
        let key = upstream_api_key_for(&self.app, &provider.settings_config)?;
        Some(AuthInfo::new(key, protocol.auth_strategy()))
    }

    /// 透传：客户端请求的剩余路径（含查询串）原样拼接到真实基础地址之后
    fn build_url(&self, base_url: &str, endpoint: &str) -> String {
        let base = base_url.trim_end_matches('/');
        if endpoint.is_empty() {
            base.to_string()
        } else if endpoint.starts_with('/') || endpoint.starts_with('?') {
            format!("{base}{endpoint}")
        } else {
            format!("{base}/{endpoint}")
        }
    }

    fn get_auth_headers(
        &self,
        auth: &AuthInfo,
    ) -> Result<Vec<(http::HeaderName, http::HeaderValue)>, ProxyError> {
        use http::HeaderName;
        Ok(match auth.strategy {
            AuthStrategy::Anthropic => vec![(
                HeaderName::from_static("x-api-key"),
                auth_header_value(&auth.api_key)?,
            )],
            AuthStrategy::Google => vec![(
                HeaderName::from_static("x-goog-api-key"),
                auth_header_value(&auth.api_key)?,
            )],
            _ => vec![(
                HeaderName::from_static("authorization"),
                auth_header_value(&format!("Bearer {}", auth.api_key))?,
            )],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(settings: Value) -> Provider {
        Provider::with_id("p".into(), "P".into(), settings, None)
    }

    #[test]
    fn protocols_follow_each_apps_own_field() {
        let oc = |npm: &str| protocol_for(&AppType::OpenCode, &json!({ "npm": npm }));
        assert_eq!(oc("@ai-sdk/anthropic"), Some(AdditiveProtocol::Anthropic));
        assert_eq!(oc("@ai-sdk/google"), Some(AdditiveProtocol::Google));
        assert_eq!(
            oc("@ai-sdk/openai-compatible"),
            Some(AdditiveProtocol::OpenAi)
        );
        assert_eq!(oc("@ai-sdk/openai"), Some(AdditiveProtocol::OpenAi));
        assert_eq!(oc("@ai-sdk/amazon-bedrock"), None);
        assert_eq!(protocol_for(&AppType::OpenCode, &json!({})), None);

        let claw = |api: &str| protocol_for(&AppType::OpenClaw, &json!({ "api": api }));
        assert_eq!(
            claw("anthropic-messages"),
            Some(AdditiveProtocol::Anthropic)
        );
        assert_eq!(claw("openai-responses"), Some(AdditiveProtocol::OpenAi));
        assert_eq!(claw("google-generative-ai"), Some(AdditiveProtocol::Google));
        assert_eq!(claw("bedrock-converse-stream"), None);

        let hermes = |mode: &str| protocol_for(&AppType::Hermes, &json!({ "api_mode": mode }));
        assert_eq!(
            hermes("anthropic_messages"),
            Some(AdditiveProtocol::Anthropic)
        );
        assert_eq!(hermes("chat_completions"), Some(AdditiveProtocol::OpenAi));
        assert_eq!(hermes("codex_responses"), Some(AdditiveProtocol::OpenAi));
        assert_eq!(
            protocol_for(&AppType::Hermes, &json!({ "base_url": "x" })),
            None
        );
    }

    #[test]
    fn adapter_extracts_real_upstream_and_auth() {
        let adapter = AdditiveAdapter::new(AppType::OpenCode);
        let p = provider(json!({
            "npm": "@ai-sdk/anthropic",
            "options": { "baseURL": "https://api.example.com/v1/", "apiKey": "sk-real" }
        }));
        assert_eq!(
            adapter.extract_base_url(&p).unwrap(),
            "https://api.example.com/v1/"
        );
        let auth = adapter.extract_auth(&p).unwrap();
        assert_eq!(auth.strategy, AuthStrategy::Anthropic);
        let headers = adapter.get_auth_headers(&auth).unwrap();
        assert_eq!(headers[0].0.as_str(), "x-api-key");
        assert_eq!(
            adapter.build_url("https://api.example.com/v1/", "/messages?beta=true"),
            "https://api.example.com/v1/messages?beta=true"
        );

        // 模板密钥与占位符不会作为凭据发往上游
        let templated = provider(json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": "https://x", "apiKey": "{env:KEY}" }
        }));
        assert!(adapter.extract_auth(&templated).is_none());
        let placeholder = provider(json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": "https://x", "apiKey": ADDITIVE_KEY_PLACEHOLDER }
        }));
        assert!(adapter.extract_auth(&placeholder).is_none());

        let hermes = AdditiveAdapter::new(AppType::Hermes);
        let p = provider(json!({
            "base_url": "https://h.example.com/v1",
            "api_key": "hk",
            "api_mode": "chat_completions"
        }));
        let auth = hermes.extract_auth(&p).unwrap();
        let headers = hermes.get_auth_headers(&auth).unwrap();
        assert_eq!(headers[0].0.as_str(), "authorization");
        assert_eq!(headers[0].1.to_str().unwrap(), "Bearer hk");
    }
}

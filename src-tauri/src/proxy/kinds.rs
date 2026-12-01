//! Typed forms of the proxy's stringly configuration values (CCS-602).
//!
//! The database and the frontend keep their string forms (no migration):
//! each type parses from and renders to exactly the strings stored today, and
//! every comparison inside the proxy happens on the enum.

use crate::provider::Provider;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Wire protocol of a Claude-app provider's upstream (`meta.apiFormat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "UpstreamApiFormat"))]
#[serde(rename_all = "snake_case")]
pub enum ApiFormat {
    /// Native Anthropic Messages (passthrough).
    #[default]
    Anthropic,
    /// OpenAI Chat Completions.
    OpenaiChat,
    /// OpenAI Responses.
    OpenaiResponses,
    /// Gemini native `generateContent`.
    GeminiNative,
}

impl ApiFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenaiChat => "openai_chat",
            Self::OpenaiResponses => "openai_responses",
            Self::GeminiNative => "gemini_native",
        }
    }

    /// Exact parse of a stored value; `None` for anything else.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "anthropic" => Some(Self::Anthropic),
            "openai_chat" => Some(Self::OpenaiChat),
            "openai_responses" => Some(Self::OpenaiResponses),
            "gemini_native" => Some(Self::GeminiNative),
            _ => None,
        }
    }

    /// Parse as the router does: unknown values mean native Anthropic.
    pub fn parse_lossy(value: &str) -> Self {
        Self::parse(value).unwrap_or_default()
    }

    /// Whether requests in this format need an Anthropic ⇄ upstream bridge.
    pub const fn needs_transform(self) -> bool {
        !matches!(self, Self::Anthropic)
    }
}

impl From<&str> for ApiFormat {
    fn from(value: &str) -> Self {
        Self::parse_lossy(value)
    }
}

impl fmt::Display for ApiFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Managed-auth kind of a provider (`meta.providerType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    /// ChatGPT Plus/Pro reverse proxy (Codex OAuth).
    CodexOauth,
    /// GitHub Copilot.
    GithubCopilot,
    /// Any other (or no) provider type.
    Other,
}

impl ProviderKind {
    pub const CODEX_OAUTH: &'static str = "codex_oauth";
    pub const GITHUB_COPILOT: &'static str = "github_copilot";

    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some(Self::CODEX_OAUTH) => Self::CodexOauth,
            Some(Self::GITHUB_COPILOT) => Self::GithubCopilot,
            _ => Self::Other,
        }
    }

    /// Kind declared by `provider.meta.providerType`.
    pub fn of(provider: &Provider) -> Self {
        Self::parse(
            provider
                .meta
                .as_ref()
                .and_then(|meta| meta.provider_type.as_deref()),
        )
    }

    pub fn is_codex_oauth(provider: &Provider) -> bool {
        Self::of(provider) == Self::CodexOauth
    }

    pub fn is_github_copilot(provider: &Provider) -> bool {
        Self::of(provider) == Self::GithubCopilot
    }
}

/// Which model a request is priced by (`pricingModelSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PricingSource {
    /// The model echoed by the upstream response (default).
    #[default]
    Response,
    /// The model the proxy sent upstream.
    Request,
}

impl PricingSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Response => crate::database::PRICING_SOURCE_RESPONSE,
            Self::Request => crate::database::PRICING_SOURCE_REQUEST,
        }
    }

    /// Exact parse of a stored value; `None` for anything else.
    pub fn parse(value: &str) -> Option<Self> {
        if value == Self::Response.as_str() {
            Some(Self::Response)
        } else if value == Self::Request.as_str() {
            Some(Self::Request)
        } else {
            None
        }
    }
}

/// Parses a stored USD amount; blank or non-numeric values mean "no limit".
fn parse_usd(value: Option<&str>) -> Option<rust_decimal::Decimal> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .and_then(|v| v.parse::<rust_decimal::Decimal>().ok())
}

impl crate::provider::ProviderMeta {
    /// Daily spend limit (`limitDailyUsd`) as a decimal amount.
    pub fn daily_limit_usd(&self) -> Option<rust_decimal::Decimal> {
        parse_usd(self.limit_daily_usd.as_deref())
    }

    /// Monthly spend limit (`limitMonthlyUsd`) as a decimal amount.
    pub fn monthly_limit_usd(&self) -> Option<rust_decimal::Decimal> {
        parse_usd(self.limit_monthly_usd.as_deref())
    }
}

/// Identity of one circuit breaker: an app's view of one provider.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BreakerKey {
    pub app: String,
    pub provider: String,
}

impl BreakerKey {
    pub fn new(app: &str, provider: &str) -> Self {
        Self {
            app: app.to_string(),
            provider: provider.to_string(),
        }
    }
}

impl From<&str> for BreakerKey {
    /// Parses the `app:provider` display form.
    fn from(value: &str) -> Self {
        let (app, provider) = value.split_once(':').unwrap_or((value, ""));
        Self::new(app, provider)
    }
}

impl fmt::Display for BreakerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.app, self.provider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_format_round_trips_its_stored_strings() {
        for format in [
            ApiFormat::Anthropic,
            ApiFormat::OpenaiChat,
            ApiFormat::OpenaiResponses,
            ApiFormat::GeminiNative,
        ] {
            assert_eq!(ApiFormat::parse(format.as_str()), Some(format));
            let json = serde_json::to_value(format).unwrap();
            assert_eq!(json, serde_json::json!(format.as_str()));
            assert_eq!(serde_json::from_value::<ApiFormat>(json).unwrap(), format);
        }
        assert_eq!(ApiFormat::parse("openai"), None);
        assert_eq!(ApiFormat::parse_lossy("openai"), ApiFormat::Anthropic);
        assert!(!ApiFormat::Anthropic.needs_transform());
        assert!(ApiFormat::GeminiNative.needs_transform());
    }

    #[test]
    fn provider_kind_and_pricing_source_parse_stored_strings() {
        assert_eq!(
            ProviderKind::parse(Some("codex_oauth")),
            ProviderKind::CodexOauth
        );
        assert_eq!(
            ProviderKind::parse(Some("github_copilot")),
            ProviderKind::GithubCopilot
        );
        assert_eq!(ProviderKind::parse(Some("other")), ProviderKind::Other);
        assert_eq!(ProviderKind::parse(None), ProviderKind::Other);
        assert_eq!(
            PricingSource::parse("request"),
            Some(PricingSource::Request)
        );
        assert_eq!(
            PricingSource::parse("response"),
            Some(PricingSource::Response)
        );
        assert_eq!(PricingSource::parse("bogus"), None);
    }

    #[test]
    fn spend_limits_parse_as_decimals() {
        let meta = crate::provider::ProviderMeta {
            limit_daily_usd: Some(" 12.50 ".to_string()),
            limit_monthly_usd: Some("abc".to_string()),
            ..Default::default()
        };
        assert_eq!(
            meta.daily_limit_usd(),
            Some("12.50".parse::<rust_decimal::Decimal>().unwrap())
        );
        assert_eq!(meta.monthly_limit_usd(), None);
        assert_eq!(
            crate::provider::ProviderMeta::default().daily_limit_usd(),
            None
        );
    }

    #[test]
    fn breaker_key_renders_app_colon_provider() {
        assert_eq!(BreakerKey::new("claude", "p1").to_string(), "claude:p1");
        assert_eq!(
            BreakerKey::from("claude:p1"),
            BreakerKey::new("claude", "p1")
        );
    }
}

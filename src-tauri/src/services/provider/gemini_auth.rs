//! Gemini authentication type detection
//!
//! Detects whether a Gemini provider uses PackyCode API Key, Google OAuth, or generic API Key.

use crate::provider::Provider;

/// Gemini authentication type enumeration
///
/// Used to optimize performance by avoiding repeated provider type detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GeminiAuthType {
    /// PackyCode provider (uses API Key)
    Packycode,
    /// Google Official (uses OAuth)
    GoogleOfficial,
    /// Generic Gemini provider (uses API Key)
    Generic,
}

// Partner Promotion Key constants
const PACKYCODE_PARTNER_KEY: &str = "packycode";
const GOOGLE_OFFICIAL_PARTNER_KEY: &str = "google-official";

// PackyCode keyword constants
const PACKYCODE_KEYWORDS: [&str; 3] = ["packycode", "packyapi", "packy"];

/// Category of the Google Official seed and preset.
const OFFICIAL_CATEGORY: &str = "official";

/// Detect Gemini provider authentication type
///
/// One-time detection to avoid repeated calls to `is_packycode_gemini` and `is_google_official_gemini`.
///
/// # Returns
///
/// - `GeminiAuthType::GoogleOfficial`: Google official, uses OAuth
/// - `GeminiAuthType::Packycode`: PackyCode provider, uses API Key
/// - `GeminiAuthType::Generic`: Other generic providers, uses API Key
pub(crate) fn detect_gemini_auth_type(provider: &Provider) -> GeminiAuthType {
    // Priority 1: Check partner_promotion_key (most reliable)
    if let Some(key) = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.partner_promotion_key.as_deref())
    {
        if key.eq_ignore_ascii_case(GOOGLE_OFFICIAL_PARTNER_KEY) {
            return GeminiAuthType::GoogleOfficial;
        }
        if key.eq_ignore_ascii_case(PACKYCODE_PARTNER_KEY) {
            return GeminiAuthType::Packycode;
        }
    }

    // Priority 2: the official category, which the seed and the Google
    // Official preset carry, so renaming the provider changes nothing (CCS-240).
    if provider.category.as_deref() == Some(OFFICIAL_CATEGORY) {
        return GeminiAuthType::GoogleOfficial;
    }

    // Priority 3: a "Google ..." name, only for a provider without an API key:
    // a custom provider named "Google AI Studio" keeps using its key (CCS-240).
    if !has_gemini_api_key(provider) {
        let name_lower = provider.name.to_ascii_lowercase();
        if name_lower == "google" || name_lower.starts_with("google ") {
            return GeminiAuthType::GoogleOfficial;
        }
    }

    // Priority 4: Check PackyCode keywords
    if contains_packycode_keyword(&provider.name) {
        return GeminiAuthType::Packycode;
    }

    if let Some(site) = provider.website_url.as_deref() {
        if contains_packycode_keyword(site) {
            return GeminiAuthType::Packycode;
        }
    }

    if let Some(base_url) = provider
        .settings_config
        .pointer("/env/GOOGLE_GEMINI_BASE_URL")
        .and_then(|v| v.as_str())
    {
        if contains_packycode_keyword(base_url) {
            return GeminiAuthType::Packycode;
        }
    }

    GeminiAuthType::Generic
}

/// The provider's env sets a non-blank `GEMINI_API_KEY`.
fn has_gemini_api_key(provider: &Provider) -> bool {
    provider
        .settings_config
        .pointer("/env/GEMINI_API_KEY")
        .and_then(|v| v.as_str())
        .is_some_and(|key| !key.trim().is_empty())
}

/// Check if string contains PackyCode related keywords (case-insensitive)
///
/// Keyword list: ["packycode", "packyapi", "packy"]
fn contains_packycode_keyword(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    PACKYCODE_KEYWORDS
        .iter()
        .any(|keyword| lower.contains(keyword))
}

/// Detect if provider is Google Official Gemini (uses OAuth authentication)
///
/// Google Official Gemini uses OAuth personal authentication, no API Key needed.
///
/// This is a convenience wrapper around `detect_gemini_auth_type`.
pub(crate) fn is_google_official_gemini(provider: &Provider) -> bool {
    detect_gemini_auth_type(provider) == GeminiAuthType::GoogleOfficial
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ProviderMeta;
    use serde_json::json;

    fn gemini(name: &str, category: Option<&str>, env: serde_json::Value) -> Provider {
        let mut provider = Provider::with_id(
            "p".to_string(),
            name.to_string(),
            json!({ "env": env }),
            None,
        );
        provider.category = category.map(str::to_string);
        provider
    }

    #[test]
    fn a_google_named_provider_with_an_api_key_is_generic() {
        let studio = gemini(
            "Google AI Studio",
            Some("custom"),
            json!({ "GEMINI_API_KEY": "AIza-key" }),
        );
        assert_eq!(detect_gemini_auth_type(&studio), GeminiAuthType::Generic);

        // Without a key the name still means Google login, as before.
        let keyless = gemini("Google AI Studio", Some("custom"), json!({}));
        assert_eq!(
            detect_gemini_auth_type(&keyless),
            GeminiAuthType::GoogleOfficial
        );
    }

    #[test]
    fn a_renamed_official_provider_stays_google_official() {
        let by_category = gemini("My Gemini", Some("official"), json!({}));
        assert_eq!(
            detect_gemini_auth_type(&by_category),
            GeminiAuthType::GoogleOfficial
        );

        let mut by_partner_key = gemini("Gemini OAuth", None, json!({}));
        by_partner_key.meta = Some(ProviderMeta {
            partner_promotion_key: Some("google-official".to_string()),
            ..ProviderMeta::default()
        });
        assert_eq!(
            detect_gemini_auth_type(&by_partner_key),
            GeminiAuthType::GoogleOfficial
        );
    }
}

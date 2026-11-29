//! Masking of credentials in transcript text (PRD §7, CCS-306).
//!
//! Session transcripts frequently contain pasted API keys or `Authorization`
//! headers. The transcript view masks the obvious shapes so they are not
//! shown (or copied) in clear text.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

/// `sk-…` style API keys (OpenAI, Anthropic `sk-ant-…`, many relays).
static SK_KEY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bsk-[A-Za-z0-9][A-Za-z0-9_\-]{11,}").expect("valid regex"));

/// `Bearer <token>` (Authorization headers, curl snippets).
static BEARER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(bearer)(\s+)[A-Za-z0-9._~+/\-]{8,}=*").expect("valid regex")
});

const MASK: &str = "****";

/// Returns `text` with API keys and bearer tokens replaced by `****`
/// (keeping a short, non-secret prefix for context).
pub fn mask_secrets(text: &str) -> Cow<'_, str> {
    if !text.contains("sk-") && !text.to_ascii_lowercase().contains("bearer") {
        return Cow::Borrowed(text);
    }
    let masked = SK_KEY_RE.replace_all(text, |caps: &regex::Captures| {
        let key = &caps[0];
        // keep "sk-" plus the vendor tag (e.g. "sk-ant-") when present
        let visible = key
            .char_indices()
            .skip(3)
            .find(|(_, c)| *c == '-')
            .map(|(i, _)| i + 1)
            .filter(|i| *i <= 8)
            .unwrap_or(3);
        format!("{}{MASK}", &key[..visible])
    });
    let masked = BEARER_RE.replace_all(&masked, |caps: &regex::Captures| {
        format!("{}{}{MASK}", &caps[1], &caps[2])
    });
    Cow::Owned(masked.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_api_keys_and_bearer_tokens() {
        let text = "export OPENAI_API_KEY=sk-proj-abcdefghijklmnop1234\n\
                    key sk-ant-api03-AAAAAAAAAAAAAAAAAAAA and\n\
                    curl -H 'Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc.def'";
        let masked = mask_secrets(text);
        assert!(!masked.contains("abcdefghijklmnop1234"));
        assert!(!masked.contains("AAAAAAAAAAAAAAAAAAAA"));
        assert!(!masked.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(masked.contains("OPENAI_API_KEY=sk-proj-****"));
        assert!(masked.contains("sk-ant-****"));
        assert!(masked.contains("Authorization: Bearer ****"));
    }

    #[test]
    fn leaves_ordinary_text_untouched() {
        for text in [
            "ask-me anything",
            "the task-list is done",
            "sk-short",
            "a bearer of good news",
        ] {
            assert_eq!(mask_secrets(text), text);
        }
    }
}

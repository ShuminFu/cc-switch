//! Masking of credentials in transcript text (PRD §7, CCS-306, CCS-915).
//!
//! Session transcripts frequently contain pasted API keys or `Authorization`
//! headers. The transcript view masks them so they are not shown (or copied)
//! in clear text: the keys of configured providers by exact match, plus the
//! well-known token shapes of [`crate::auth::redact`].

use std::borrow::Cow;

use crate::auth::redact::{self, MaskStyle};

/// Returns `text` with API keys and bearer tokens replaced by `****`
/// (keeping a short, non-secret prefix for context).
pub fn mask_secrets(text: &str) -> Cow<'_, str> {
    redact::mask_text(text, MaskStyle::Stars)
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

    /// CCS-915: provider keys of any shape are masked once known.
    #[test]
    fn masks_known_provider_keys() {
        let _guard = redact::known_secrets_lock();
        redact::set_known_secrets(["opaque-relay-key-9f8e7d6c".to_string()]);
        let masked = mask_secrets("my key is opaque-relay-key-9f8e7d6c, ok");
        assert!(!masked.contains("opaque-relay-key-9f8e7d6c"), "{masked}");
        assert!(masked.contains("****"));
        redact::set_known_secrets(Vec::new());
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

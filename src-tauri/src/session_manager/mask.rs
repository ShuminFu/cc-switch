//! Credential masking for session text (UX-11 search index, UX-12 export).
//!
//! Mirrors `src/utils/redactSecrets.ts` (the transcript view's "mask
//! secrets" toggle): provider API keys, AWS key ids, bearer tokens,
//! `KEY=value` assignments for secret-looking names and JSON fields whose
//! name looks secret. All shapes are one alternation, so the text is scanned
//! once. Rust's `regex` has no back-references, so the `KEY="value"` form
//! keeps whatever follows the masked value.

use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;

/// Each branch captures the part that is kept in `pN` (plus `q`, a closing
/// quote); the rest of the match is the secret.
fn pattern() -> &'static Regex {
    static P: OnceLock<Regex> = OnceLock::new();
    P.get_or_init(|| {
        Regex::new(concat!(
            r"(?P<p1>\b(?:sk-(?:ant-|proj-)?|xai-|AIza))[A-Za-z0-9_-]{8,}",
            r"|(?P<p2>\b(?:AKIA|ASIA))[A-Z0-9]{12,}\b",
            r"|(?P<p3>\b(?i:bearer)\s+)[A-Za-z0-9._~+/=-]{8,}",
            r#"|(?P<p4>\b[A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD)[A-Z0-9_]*\s*[=:]\s*["']?)[^\s"']{4,}"#,
            r#"|(?P<p5>(?i:"[\w-]*(?:key|token|secret|password)[\w-]*"\s*:\s*"))[^"]{4,}(?P<q>")"#,
        ))
        .expect("valid mask regex")
    })
}

/// The same credential shapes for scanning outbound prompts (RT-08), with
/// ASCII word boundaries so the regex stays on its fast DFA path for
/// non-ASCII text. Group `s` is the secret itself.
pub fn secret_scan_pattern() -> &'static Regex {
    static P: OnceLock<Regex> = OnceLock::new();
    P.get_or_init(|| {
        Regex::new(concat!(
            r"(?-u:\b)(?:sk-(?:ant-|proj-)?|xai-|AIza)(?P<s1>[A-Za-z0-9_-]{8,})",
            r"|(?-u:\b)(?:AKIA|ASIA)(?P<s2>[A-Z0-9]{12,})(?-u:\b)",
            r"|(?-u:\b)(?i:bearer)[ \t]+(?P<s3>[A-Za-z0-9._~+/=-]{8,})",
            r#"|(?-u:\b)[A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD)[A-Z0-9_]*[ \t]*[=:][ \t]*["']?(?P<s4>[^\s"']{4,})"#,
            r#"|(?i:"[A-Za-z0-9_-]*(?:key|token|secret|password)[A-Za-z0-9_-]*"[ \t]*:[ \t]*")(?P<s5>[^"]{4,})""#,
        ))
        .expect("valid secret scan regex")
    })
}

/// Return `text` with credentials replaced by `••••`.
pub fn mask_secrets(text: &str) -> Cow<'_, str> {
    pattern().replace_all(text, |caps: &regex::Captures<'_>| {
        let kept = ["p1", "p2", "p3", "p4", "p5"]
            .iter()
            .find_map(|g| caps.name(g))
            .map_or("", |m| m.as_str());
        let quote = caps.name("q").map_or("", |m| m.as_str());
        format!("{kept}••••{quote}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_the_same_shapes_as_the_frontend() {
        let text = "key sk-ant-abcdefghijkl and AKIAABCDEFGHIJKLMNOP, \
                    Authorization: Bearer abc.def.ghi123, OPENAI_API_KEY=sk12345678 \
                    {\"api_key\": \"secretvalue\"} AIzaSyABCDEFGH12";
        let masked = mask_secrets(text);
        for secret in [
            "abcdefghijkl",
            "ABCDEFGHIJKLMNOP",
            "abc.def.ghi123",
            "sk12345678",
            "secretvalue",
            "SyABCDEFGH12",
        ] {
            assert!(!masked.contains(secret), "{secret} leaked: {masked}");
        }
        assert!(masked.contains("sk-ant-••••"));
        assert!(masked.contains("Bearer ••••"));
        assert!(masked.contains("OPENAI_API_KEY=••••"));
        assert!(masked.contains("\"api_key\": \"••••\""));
    }

    #[test]
    fn leaves_plain_text_alone() {
        let text = "max_tokens: 1000, the task is done";
        assert!(matches!(mask_secrets(text), Cow::Borrowed(_)));
    }
}

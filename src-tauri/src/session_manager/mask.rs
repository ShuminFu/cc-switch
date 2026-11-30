//! Credential masking for session text (UX-11 search index, UX-12 export).
//!
//! Mirrors `src/utils/redactSecrets.ts` (the transcript view's "mask
//! secrets" toggle): provider API keys, AWS key ids, bearer tokens,
//! `KEY=value` assignments for secret-looking names and JSON fields whose
//! name looks secret. Rust's `regex` has no back-references, so the
//! `KEY="value"` form keeps whatever follows the masked value.

use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;

fn patterns() -> &'static [(Regex, &'static str)] {
    static P: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    P.get_or_init(|| {
        [
            (r"\b(sk-(?:ant-|proj-)?|xai-|AIza)[A-Za-z0-9_-]{8,}", "${1}••••"),
            (r"\b(AKIA|ASIA)[A-Z0-9]{12,}\b", "${1}••••"),
            (r"(?i)\b(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}", "${1}••••"),
            (
                r#"\b([A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD)[A-Z0-9_]*)(\s*[=:]\s*)(["']?)[^\s"']{4,}"#,
                "${1}${2}${3}••••",
            ),
            (
                r#"(?i)("[\w-]*(?:key|token|secret|password)[\w-]*"\s*:\s*")[^"]{4,}(")"#,
                "${1}••••${2}",
            ),
        ]
        .into_iter()
        .map(|(re, rep)| (Regex::new(re).expect("valid mask regex"), rep))
        .collect()
    })
}

/// Return `text` with credentials replaced by `••••`.
pub fn mask_secrets(text: &str) -> Cow<'_, str> {
    let mut out: Cow<'_, str> = Cow::Borrowed(text);
    for (re, rep) in patterns() {
        if re.is_match(&out) {
            out = Cow::Owned(re.replace_all(&out, *rep).into_owned());
        }
    }
    out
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
        assert!(masked.contains("OPENAI_API_KEY=••••"));
        assert!(masked.contains("\"api_key\": \"••••\""));
    }

    #[test]
    fn leaves_plain_text_alone() {
        let text = "max_tokens: 1000, the task is done";
        assert!(matches!(mask_secrets(text), Cow::Borrowed(_)));
    }
}

//! Session export / share (CCS-722).
//!
//! A transcript is exported as Markdown, HTML or JSON. Everything that ends
//! up in the file goes through [`redact`] first, which layers:
//!
//! * the transcript masking of `mask.rs` (`sk-…` keys, `Bearer` tokens);
//! * `proxy::redact` for URLs (userinfo, credential query values) and
//!   credential headers (`Authorization:`, `x-api-key:`, …);
//! * credential assignments (`ANTHROPIC_AUTH_TOKEN=…`, `"apiKey": "…"`);
//! * well-known token shapes (Google `AIza…`, GitHub `ghp_…`, AWS `AKIA…`,
//!   GitLab `glpat-…`, xAI `xai-…`, JWTs).

use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::Serialize;

use super::SessionMessage;
use crate::proxy::redact::{is_secret_header, redact_url};

const MASK: &str = "***";

static URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s"'<>`)\]]+"#).expect("valid regex"));

static HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?im)\b([A-Za-z][A-Za-z0-9-]*)(\s*:\s*)([^\r\n"',;]+)"#).expect("valid regex")
});

static ASSIGNMENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b([A-Z0-9_]*(?:API_KEY|APIKEY|AUTH_TOKEN|ACCESS_TOKEN|REFRESH_TOKEN|SECRET|PASSWORD|ACCESS_KEY|TOKEN)[A-Z0-9_]*)(\s*[=:]\s*)(["']?)([^\s"'&]{4,})"#,
    )
    .expect("valid regex")
});

static JSON_SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)("(?:api[_-]?key|apikey|auth[_-]?token|access[_-]?token|refresh[_-]?token|client[_-]?secret|secret|password|token|authorization)"\s*:\s*")([^"]*)(")"#,
    )
    .expect("valid regex")
});

static TOKEN_SHAPES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\bAIza[0-9A-Za-z_\-]{30,}",
        r"|\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}",
        r"|\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"|\bglpat-[A-Za-z0-9_\-]{16,}",
        r"|\bxai-[A-Za-z0-9]{20,}",
        r"|\bAKIA[0-9A-Z]{16}\b",
        r"|\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
    ))
    .expect("valid regex")
});

/// Remove credentials from `text` (see the module docs).
pub fn redact(text: &str) -> String {
    let text = super::mask::mask_secrets(text).into_owned();
    let text = URL_RE.replace_all(&text, |c: &Captures| redact_url(&c[0]));
    let text = HEADER_RE.replace_all(&text, |c: &Captures| {
        if is_secret_header(&c[1]) {
            format!("{}{}{MASK}", &c[1], &c[2])
        } else {
            c[0].to_string()
        }
    });
    let text =
        JSON_SECRET_RE.replace_all(&text, |c: &Captures| format!("{}{MASK}{}", &c[1], &c[3]));
    let text = ASSIGNMENT_RE.replace_all(&text, |c: &Captures| {
        // `MAX_TOKENS=4096` is a limit, not a credential.
        if c[4].chars().all(|ch| ch.is_ascii_digit()) {
            return c[0].to_string();
        }
        format!("{}{}{}{MASK}", &c[1], &c[2], &c[3])
    });
    TOKEN_SHAPES_RE.replace_all(&text, MASK).into_owned()
}

/// Export format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Markdown,
    Html,
    Json,
}

impl ExportFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.to_ascii_lowercase().as_str() {
            "markdown" | "md" => Ok(Self::Markdown),
            "html" => Ok(Self::Html),
            "json" => Ok(Self::Json),
            other => Err(format!("Unsupported export format: {other}")),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Json => "json",
        }
    }
}

/// What is exported besides the messages.
#[derive(Debug, Clone, Default)]
pub struct ExportMeta {
    pub provider_id: String,
    pub session_id: String,
    pub title: Option<String>,
    pub project_dir: Option<String>,
}

fn format_ts(ts: Option<i64>) -> Option<String> {
    ts.and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| t.to_rfc3339())
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonExport<'a> {
    format: &'static str,
    exported_at: String,
    provider_id: &'a str,
    session_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_dir: Option<String>,
    messages: Vec<JsonMessage>,
}

#[derive(Serialize)]
struct JsonMessage {
    role: String,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ts: Option<i64>,
}

/// Render a redacted export of a transcript.
pub fn render(meta: &ExportMeta, messages: &[SessionMessage], format: ExportFormat) -> String {
    let title = meta.title.as_deref().map(redact);
    let project_dir = meta.project_dir.as_deref().map(redact);
    let heading = title
        .clone()
        .unwrap_or_else(|| format!("Session {}", meta.session_id));
    match format {
        ExportFormat::Json => {
            let doc = JsonExport {
                format: "cc-switch-session/1",
                exported_at: chrono::Utc::now().to_rfc3339(),
                provider_id: &meta.provider_id,
                session_id: &meta.session_id,
                title,
                project_dir,
                messages: messages
                    .iter()
                    .map(|m| JsonMessage {
                        role: m.role.clone(),
                        content: redact(&m.content),
                        ts: m.ts,
                    })
                    .collect(),
            };
            serde_json::to_string_pretty(&doc).unwrap_or_default()
        }
        ExportFormat::Markdown => {
            let mut out = format!(
                "# {heading}\n\n- Provider: {}\n- Session: `{}`\n",
                meta.provider_id, meta.session_id
            );
            if let Some(dir) = &project_dir {
                out.push_str(&format!("- Directory: `{dir}`\n"));
            }
            out.push('\n');
            for m in messages {
                out.push_str(&format!("## {}", m.role));
                if let Some(ts) = format_ts(m.ts) {
                    out.push_str(&format!(" · {ts}"));
                }
                out.push_str("\n\n");
                out.push_str(&redact(&m.content));
                out.push_str("\n\n");
            }
            out
        }
        ExportFormat::Html => {
            let mut out = format!(
                "<!doctype html>\n<html><head><meta charset=\"utf-8\">\
                 <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\
                 <title>{}</title><style>body{{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem}}\
                 .m{{border:1px solid #ddd;border-radius:8px;padding:.75rem;margin:.75rem 0}}\
                 .r{{font-weight:600;font-size:.85rem;color:#555}}pre{{white-space:pre-wrap;word-break:break-word;margin:.5rem 0 0}}</style></head><body>\n",
                escape_html(&heading)
            );
            out.push_str(&format!(
                "<h1>{}</h1>\n<p>Provider: {} · Session: <code>{}</code></p>\n",
                escape_html(&heading),
                escape_html(&meta.provider_id),
                escape_html(&meta.session_id)
            ));
            if let Some(dir) = &project_dir {
                out.push_str(&format!(
                    "<p>Directory: <code>{}</code></p>\n",
                    escape_html(dir)
                ));
            }
            for m in messages {
                out.push_str(&format!(
                    "<div class=\"m\"><div class=\"r\">{}{}</div><pre>{}</pre></div>\n",
                    escape_html(&m.role),
                    format_ts(m.ts)
                        .map(|t| format!(" · {}", escape_html(&t)))
                        .unwrap_or_default(),
                    escape_html(&redact(&m.content))
                ));
            }
            out.push_str("</body></html>\n");
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Secrets planted in every place a transcript can carry them.
    const PLANTED: &[&str] = &[
        "sk-ant-api03-PLANTEDSECRETAAAAAAAAAAAA",
        "sk-proj-PLANTEDSECRETBBBBBBBBBBBB",
        "PLANTEDBEARERTOKEN123456",
        "AIzaSyPLANTEDSECRETCCCCCCCCCCCCCCCCCCCC",
        "ghp_PLANTEDSECRETDDDDDDDDDDDDDDDD",
        "AKIAPLANTEDSECRET123",
        "PLANTEDXAPIKEYVALUE",
        "PLANTEDENVTOKENVALUE",
        "PLANTEDJSONKEYVALUE",
        "PLANTEDURLKEYVALUE",
        "PLANTEDPASSWORD",
        "xai-PLANTEDSECRETEEEEEEEEEEEEEEEE",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJQTEFOVEVEIn0.PLANTEDsignature123",
    ];

    fn transcript() -> Vec<SessionMessage> {
        let msg = |role: &str, content: &str| SessionMessage {
            role: role.into(),
            content: content.into(),
            ts: Some(1_767_600_000_000),
        };
        vec![
            msg(
                "user",
                "export ANTHROPIC_AUTH_TOKEN=PLANTEDENVTOKENVALUE\n\
                 my key is sk-ant-api03-PLANTEDSECRETAAAAAAAAAAAA and sk-proj-PLANTEDSECRETBBBBBBBBBBBB",
            ),
            msg(
                "assistant",
                "curl -H 'Authorization: Bearer PLANTEDBEARERTOKEN123456' \
                 -H 'x-api-key: PLANTEDXAPIKEYVALUE' \
                 'https://api.example.com/v1?key=PLANTEDURLKEYVALUE&model=x'",
            ),
            msg(
                "tool",
                r#"{"apiKey": "PLANTEDJSONKEYVALUE", "password":"PLANTEDPASSWORD", "model": "gpt"}
GOOGLE_API_KEY: AIzaSyPLANTEDSECRETCCCCCCCCCCCCCCCCCCCC
token ghp_PLANTEDSECRETDDDDDDDDDDDDDDDD aws AKIAPLANTEDSECRET123 xai-PLANTEDSECRETEEEEEEEEEEEEEEEE
jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJQTEFOVEVEIn0.PLANTEDsignature123"#,
            ),
        ]
    }

    fn meta() -> ExportMeta {
        ExportMeta {
            provider_id: "claude".into(),
            session_id: "abc".into(),
            title: Some("debug sk-proj-PLANTEDSECRETBBBBBBBBBBBB".into()),
            project_dir: Some("/home/u/proj".into()),
        }
    }

    #[test]
    fn exports_contain_no_planted_secrets() {
        for format in [
            ExportFormat::Markdown,
            ExportFormat::Html,
            ExportFormat::Json,
        ] {
            let out = render(&meta(), &transcript(), format);
            for secret in PLANTED {
                assert!(!out.contains(secret), "{format:?} leaked {secret}:\n{out}");
            }
            // Non-secret content survives.
            assert!(out.contains("api.example.com"), "{format:?}");
            assert!(out.contains("/home/u/proj"), "{format:?}");
        }
    }

    #[test]
    fn json_export_is_valid_and_html_is_escaped() {
        let json: serde_json::Value =
            serde_json::from_str(&render(&meta(), &transcript(), ExportFormat::Json)).unwrap();
        assert_eq!(json["messages"].as_array().unwrap().len(), 3);
        assert_eq!(json["sessionId"], "abc");

        let html = render(
            &meta(),
            &[SessionMessage {
                role: "user".into(),
                content: "<script>alert(1)</script>".into(),
                ts: None,
            }],
            ExportFormat::Html,
        );
        assert!(!html.contains("<script>alert"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn ordinary_text_is_untouched() {
        for text in [
            "Content-Type: application/json",
            "the token budget is large",
            "set MAX_TOKENS=4096",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn format_parsing() {
        assert_eq!(ExportFormat::parse("md").unwrap(), ExportFormat::Markdown);
        assert_eq!(ExportFormat::parse("HTML").unwrap().extension(), "html");
        assert!(ExportFormat::parse("pdf").is_err());
    }
}

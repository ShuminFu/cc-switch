//! FEAT-16: export one session's transcript as Markdown or JSON.
//!
//! Every message and metadata string goes through `log_redact::redact_secrets`
//! first, so API keys, bearer tokens and `"apiKey": "…"` fields pasted into a
//! conversation don't leave the machine in the exported file.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::log_redact::redact_secrets;
use crate::session_manager::SessionMessage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionExportFormat {
    Markdown,
    Json,
}

impl SessionExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }
}

/// What the export header shows about the session.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionExportMeta {
    pub provider_id: String,
    pub session_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_dir: Option<String>,
}

fn rfc3339(ts_ms: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ts_ms).map(|d| d.to_rfc3339())
}

/// Longest run of backticks in `text`, so a fence can always enclose it.
fn fence_for(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

pub fn render(
    meta: &SessionExportMeta,
    messages: &[SessionMessage],
    format: SessionExportFormat,
) -> String {
    let title = meta
        .title
        .as_deref()
        .map(redact_secrets)
        .unwrap_or_else(|| meta.session_id.clone());
    let project_dir = meta.project_dir.as_deref().map(redact_secrets);
    match format {
        SessionExportFormat::Json => {
            let items: Vec<_> = messages
                .iter()
                .map(|m| {
                    json!({
                        "role": m.role,
                        "content": redact_secrets(&m.content),
                        "ts": m.ts.and_then(rfc3339),
                    })
                })
                .collect();
            let doc = json!({
                "providerId": meta.provider_id,
                "sessionId": meta.session_id,
                "title": title,
                "projectDir": project_dir,
                "redacted": true,
                "messages": items,
            });
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string())
        }
        SessionExportFormat::Markdown => {
            let mut out = format!("# {title}\n\n");
            out.push_str(&format!("- Provider: `{}`\n", meta.provider_id));
            out.push_str(&format!("- Session: `{}`\n", meta.session_id));
            if let Some(dir) = &project_dir {
                out.push_str(&format!("- Project: `{dir}`\n"));
            }
            out.push_str("- Secrets: redacted\n");
            for m in messages {
                let content = redact_secrets(&m.content);
                out.push_str(&format!("\n## {}", m.role));
                if let Some(ts) = m.ts.and_then(rfc3339) {
                    out.push_str(&format!(" · {ts}"));
                }
                out.push_str("\n\n");
                // Keep the transcript verbatim: a fence longer than any run of
                // backticks inside it.
                let fence = fence_for(&content);
                out.push_str(&format!("{fence}text\n{content}\n{fence}\n"));
            }
            out
        }
    }
}

/// Writes an export file readable only by the user: 0600, also when it
/// replaces an existing file (session content can hold secrets the redaction
/// did not recognise).
pub fn write_export_file(path: &std::path::Path, text: &str) -> Result<(), crate::error::AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| crate::error::AppError::io(parent, e))?;
    }
    crate::config::atomic_write_with(
        path,
        text.as_bytes(),
        crate::config::NewFileMode::AlwaysPrivate,
    )
}

/// A file name for the save dialog: the title's safe characters, else the id.
pub fn default_file_name(meta: &SessionExportMeta, format: SessionExportFormat) -> String {
    let base: String = meta
        .title
        .as_deref()
        .unwrap_or(&meta.session_id)
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "session" } else { base };
    format!("{base}.{}", format.extension())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> SessionExportMeta {
        SessionExportMeta {
            provider_id: "claude".into(),
            session_id: "abc-123".into(),
            title: Some("Fix the proxy".into()),
            project_dir: Some("/work/app".into()),
        }
    }

    fn msgs() -> Vec<SessionMessage> {
        vec![
            SessionMessage {
                role: "user".into(),
                content: "my key is sk-ant-abcdefghijklmnop and ```code```".into(),
                ts: Some(1_700_000_000_000),
            },
            SessionMessage {
                role: "assistant".into(),
                content: "Use header Authorization: Bearer abcdefghijklmnopqrst".into(),
                ts: None,
            },
        ]
    }

    #[test]
    fn markdown_has_header_roles_and_no_secrets() {
        let md = render(&meta(), &msgs(), SessionExportFormat::Markdown);
        assert!(md.starts_with("# Fix the proxy\n"));
        assert!(md.contains("- Project: `/work/app`"));
        assert!(md.contains("## user · 2023-11-14T"));
        assert!(md.contains("## assistant\n"));
        assert!(!md.contains("abcdefghijklmnop"));
        assert!(md.contains("sk-***"));
        // The fence is longer than the backticks inside the message.
        assert!(md.contains("````text\n"));
    }

    #[test]
    fn json_round_trips_and_is_redacted() {
        let out = render(&meta(), &msgs(), SessionExportFormat::Json);
        let v: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(v["sessionId"], "abc-123");
        assert_eq!(v["redacted"], true);
        assert_eq!(v["messages"].as_array().map(Vec::len), Some(2));
        assert_eq!(v["messages"][1]["role"], "assistant");
        assert!(v["messages"][1]["ts"].is_null());
        assert!(!out.contains("abcdefghijklmnopqrst"));
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(
            default_file_name(&meta(), SessionExportFormat::Markdown),
            "Fix-the-proxy.md"
        );
        let untitled = SessionExportMeta {
            title: Some("///".into()),
            ..meta()
        };
        assert_eq!(
            default_file_name(&untitled, SessionExportFormat::Json),
            "session.json"
        );
    }

    /// FEAT-16: exports are written owner-only, also over an existing file.
    #[cfg(unix)]
    #[test]
    fn export_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("out").join("session.md");
        write_export_file(&path, "hello").expect("write");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        write_export_file(&path, "again").expect("rewrite");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "again");
    }
}

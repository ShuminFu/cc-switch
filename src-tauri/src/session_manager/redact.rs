//! 会话内容脱敏与导出（FEAT-03）。

use once_cell::sync::Lazy;
use regex::Regex;

use super::SessionMessage;

/// (正则, 替换文本)。按顺序应用：更具体的格式在前，避免被通用规则先吞掉。
static SECRET_PATTERNS: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    let rules: &[(&str, &str)] = &[
        // PEM 私钥块
        (
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
            "[REDACTED:private-key]",
        ),
        // Anthropic
        (r"sk-ant-[A-Za-z0-9_\-]{20,}", "[REDACTED:anthropic-key]"),
        // OpenAI / 通用 sk-（含 sk-proj-）
        (r"sk-(?:proj-)?[A-Za-z0-9_\-]{20,}", "[REDACTED:api-key]"),
        // AWS Access Key ID
        (r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", "[REDACTED:aws-key]"),
        // GitHub tokens
        (r"\bgh[pousr]_[A-Za-z0-9]{30,}\b", "[REDACTED:github-token]"),
        (
            r"\bgithub_pat_[A-Za-z0-9_]{30,}\b",
            "[REDACTED:github-token]",
        ),
        // Google API key
        (r"\bAIza[0-9A-Za-z_\-]{35}\b", "[REDACTED:google-key]"),
        // Slack
        (
            r"\bxox[abposr]-[A-Za-z0-9\-]{10,}\b",
            "[REDACTED:slack-token]",
        ),
        // npm
        (r"\bnpm_[A-Za-z0-9]{36}\b", "[REDACTED:npm-token]"),
        // JWT
        (
            r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
            "[REDACTED:jwt]",
        ),
        // Authorization: Bearer <token>
        (
            r"(?i)\b(bearer)\s+[A-Za-z0-9._~+/\-]{16,}=*",
            "$1 [REDACTED]",
        ),
        // key=value / "api_key": "..." 形式
        (
            r#"(?i)((?:api[_-]?key|secret|token|password|passwd)["']?\s*[:=]\s*["']?)[^\s"',;]{8,}"#,
            "${1}[REDACTED]",
        ),
        // 邮箱
        (
            r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b",
            "[REDACTED:email]",
        ),
    ];
    rules
        .iter()
        .map(|(pattern, replacement)| {
            (
                Regex::new(pattern).expect("valid built-in redaction pattern"),
                *replacement,
            )
        })
        .collect()
});

/// 把文本中的常见密钥 / 令牌 / 邮箱替换为占位符。
pub fn redact_secrets(text: &str) -> String {
    let mut out = text.to_string();
    for (re, replacement) in SECRET_PATTERNS.iter() {
        if re.is_match(&out) {
            out = re.replace_all(&out, *replacement).into_owned();
        }
    }
    out
}

/// 导出格式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Markdown,
    Jsonl,
}

impl ExportFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "markdown" | "md" => Some(Self::Markdown),
            "jsonl" => Some(Self::Jsonl),
            _ => None,
        }
    }
}

/// 把会话消息渲染为导出文本；`mask=true` 时先脱敏。
pub fn render_export(
    messages: &[SessionMessage],
    format: ExportFormat,
    mask: bool,
    title: Option<&str>,
) -> String {
    let content = |m: &SessionMessage| {
        if mask {
            redact_secrets(&m.content)
        } else {
            m.content.clone()
        }
    };
    match format {
        ExportFormat::Jsonl => messages
            .iter()
            .map(|m| {
                serde_json::json!({
                    "role": m.role,
                    "content": content(m),
                    "ts": m.ts,
                })
                .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n"),
        ExportFormat::Markdown => {
            let mut out = String::new();
            if let Some(title) = title {
                out.push_str(&format!(
                    "# {}\n\n",
                    if mask {
                        redact_secrets(title)
                    } else {
                        title.to_string()
                    }
                ));
            }
            for m in messages {
                out.push_str(&format!("## {}\n\n{}\n\n", m.role, content(m)));
            }
            out
        }
    }
}

/// 批量导出中的一个会话
pub struct BatchExportEntry<'a> {
    pub provider_id: &'a str,
    pub session_id: &'a str,
    pub title: Option<&'a str>,
    pub messages: &'a [SessionMessage],
}

/// 把多个会话导出到一个文件（FEAT-03 批量导出）。
///
/// Markdown：逐个会话拼接，会话之间以分隔线隔开；JSONL：每行额外带
/// `provider` 与 `sessionId`，便于下游按会话分组。
pub fn render_batch_export(
    entries: &[BatchExportEntry<'_>],
    format: ExportFormat,
    mask: bool,
) -> String {
    match format {
        ExportFormat::Markdown => entries
            .iter()
            .map(|entry| {
                let title = entry
                    .title
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{} · {}", entry.provider_id, entry.session_id));
                render_export(entry.messages, ExportFormat::Markdown, mask, Some(&title))
            })
            .collect::<Vec<_>>()
            .join("\n\n---\n\n"),
        ExportFormat::Jsonl => entries
            .iter()
            .flat_map(|entry| {
                entry.messages.iter().map(move |m| {
                    let content = if mask {
                        redact_secrets(&m.content)
                    } else {
                        m.content.clone()
                    };
                    serde_json::json!({
                        "provider": entry.provider_id,
                        "sessionId": entry.session_id,
                        "role": m.role,
                        "content": content,
                        "ts": m.ts,
                    })
                    .to_string()
                })
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_secret_formats() {
        let samples = [
            ("sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345", "anthropic"),
            ("sk-proj-abcdefghijklmnopqrstuvwxyz0123", "openai"),
            ("AKIAIOSFODNN7EXAMPLE", "aws"),
            ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "github"),
            (
                "github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz",
                "github pat",
            ),
            ("AIzaSyA-abcdefghijklmnopqrstuvwxyz01234", "google"),
            ("xoxb-1234567890-abcdefghij", "slack"),
            ("npm_abcdefghijklmnopqrstuvwxyz0123456789", "npm"),
            (
                "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N",
                "jwt",
            ),
            ("Authorization: Bearer abcdefghijklmnop1234567890", "bearer"),
            ("api_key=supersecretvalue123", "key=value"),
            ("contact me at someone@example.com", "email"),
            (
                "-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY-----",
                "pem",
            ),
        ];
        for (secret, label) in samples {
            let out = redact_secrets(&format!("before {secret} after"));
            assert!(out.contains("[REDACTED"), "{label}: {out}");
            assert!(out.starts_with("before "), "{label}: {out}");
            assert!(out.ends_with(" after"), "{label}: {out}");
        }
        assert_eq!(redact_secrets("nothing secret here"), "nothing secret here");
    }

    #[test]
    fn jsonl_export_round_trips_message_count() {
        let messages = vec![
            SessionMessage {
                role: "user".into(),
                content: "my key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345".into(),
                ts: Some(1),
                truncated_bytes: None,
            },
            SessionMessage {
                role: "assistant".into(),
                content: "line one\nline two".into(),
                ts: None,
                truncated_bytes: None,
            },
        ];
        let jsonl = render_export(&messages, ExportFormat::Jsonl, true, None);
        let parsed: Vec<serde_json::Value> = jsonl
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(parsed.len(), messages.len());
        assert!(!jsonl.contains("sk-ant-api03"));
        assert_eq!(parsed[1]["content"], "line one\nline two");

        let md = render_export(&messages, ExportFormat::Markdown, false, Some("Demo"));
        assert!(md.starts_with("# Demo\n"));
        assert!(md.contains("sk-ant-api03"), "unmasked export keeps content");
    }

    #[test]
    fn batch_export_tags_lines_and_separates_sessions() {
        let msgs = vec![SessionMessage {
            role: "user".into(),
            content: "key sk-ant-abcdefghijklmnopqrstuvwxyz0123".into(),
            ts: None,
            truncated_bytes: None,
        }];
        let entries = [
            BatchExportEntry {
                provider_id: "claude",
                session_id: "s1",
                title: Some("First"),
                messages: &msgs,
            },
            BatchExportEntry {
                provider_id: "codex",
                session_id: "s2",
                title: None,
                messages: &msgs,
            },
        ];
        let jsonl = render_batch_export(&entries, ExportFormat::Jsonl, true);
        let lines: Vec<serde_json::Value> = jsonl
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1]["sessionId"], "s2");
        assert!(!jsonl.contains("abcdefghijklmnop"), "masked");

        let md = render_batch_export(&entries, ExportFormat::Markdown, true);
        assert!(md.contains("# First"));
        assert!(md.contains("codex · s2"));
        assert!(md.contains("\n---\n"));
    }
}

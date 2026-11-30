//! Session export to Markdown or a self-contained HTML file (UX-12).
//!
//! The HTML has inline CSS only (no scripts, fonts or remote resources), so
//! it opens offline and is safe to share. Message text is escaped, never
//! interpreted. With `mask` on, credentials are replaced by `••••` using the
//! same patterns as the transcript view (`mask::mask_secrets`).

use std::borrow::Cow;
use std::fmt::Write as _;

use serde::Deserialize;

use super::mask::mask_secrets;
use super::SessionMessage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Markdown,
    Html,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Markdown => "md",
            ExportFormat::Html => "html",
        }
    }
}

/// Header information shown above the transcript.
#[derive(Debug, Clone, Default)]
pub struct ExportHeader {
    pub title: String,
    pub provider_id: String,
    pub session_id: String,
    pub project_dir: Option<String>,
    /// Pre-formatted export time.
    pub exported_at: String,
}

fn text(content: &str, mask: bool) -> Cow<'_, str> {
    if mask {
        mask_secrets(content)
    } else {
        Cow::Borrowed(content)
    }
}

fn role_label(role: &str) -> String {
    let mut chars = role.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Message".to_string(),
    }
}

fn format_ts(ts: Option<i64>) -> Option<String> {
    let ts = ts?;
    // Session timestamps are milliseconds; accept seconds too.
    let ms = if ts < 100_000_000_000 { ts * 1000 } else { ts };
    chrono::DateTime::from_timestamp_millis(ms).map(|d| {
        d.with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string()
    })
}

/// Longest run of backticks in `s`, so fenced content cannot close the fence.
fn fence_for(s: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in s.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

pub fn render_markdown(header: &ExportHeader, messages: &[SessionMessage], mask: bool) -> String {
    let body_len: usize = messages.iter().map(|m| m.content.len() + 64).sum();
    let mut out = String::with_capacity(body_len + 512);
    let _ = writeln!(out, "# {}\n", header.title.replace('\n', " "));
    let _ = writeln!(out, "- Provider: `{}`", header.provider_id);
    let _ = writeln!(out, "- Session: `{}`", header.session_id);
    if let Some(dir) = &header.project_dir {
        let _ = writeln!(out, "- Project: `{dir}`");
    }
    let _ = writeln!(out, "- Messages: {}", messages.len());
    let _ = writeln!(out, "- Exported: {}", header.exported_at);
    if mask {
        out.push_str("- Secrets: masked\n");
    }
    out.push_str("\n---\n");
    for m in messages {
        out.push_str("\n## ");
        out.push_str(&role_label(&m.role));
        if let Some(ts) = format_ts(m.ts) {
            out.push_str(" · ");
            out.push_str(&ts);
        }
        out.push_str("\n\n");
        let content = text(&m.content, mask);
        // Tool output and other non-prose roles keep their layout in a fence.
        let role = m.role.to_ascii_lowercase();
        if role == "tool" || role == "function" {
            let fence = fence_for(&content);
            let _ = write!(out, "{fence}\n{content}\n{fence}\n");
        } else {
            out.push_str(content.trim_end());
            out.push('\n');
        }
    }
    out
}

fn escape_html_into(out: &mut String, s: &str) {
    // Copy unescaped runs as slices; all escaped characters are ASCII.
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

const HTML_STYLE: &str = "\
:root{color-scheme:light dark;--bg:#f7f7f8;--fg:#1f2328;--muted:#656d76;--card:#fff;--border:#d0d7de;--user:#0969da;--assistant:#1a7f37;--other:#8250df}\
@media(prefers-color-scheme:dark){:root{--bg:#0d1117;--fg:#e6edf3;--muted:#8d96a0;--card:#161b22;--border:#30363d;--user:#4493f8;--assistant:#3fb950;--other:#a371f7}}\
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:14px/1.55 -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif}\
main{max-width:920px;margin:0 auto;padding:32px 20px}h1{font-size:22px;margin:0 0 8px}\
dl{display:grid;grid-template-columns:max-content 1fr;gap:2px 12px;color:var(--muted);font-size:12px;margin:0 0 24px}dd{margin:0;word-break:break-all}\
article{background:var(--card);border:1px solid var(--border);border-left:4px solid var(--other);border-radius:8px;padding:12px 16px;margin:0 0 12px}\
article.user{border-left-color:var(--user)}article.assistant{border-left-color:var(--assistant)}\
header{display:flex;gap:12px;align-items:baseline;font-size:12px;color:var(--muted);margin-bottom:6px}header strong{color:var(--fg);font-size:13px}\
pre{margin:0;white-space:pre-wrap;word-wrap:break-word;font:13px/1.5 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}";

pub fn render_html(header: &ExportHeader, messages: &[SessionMessage], mask: bool) -> String {
    let body_len: usize = messages.iter().map(|m| m.content.len() + 160).sum();
    let mut out = String::with_capacity(body_len + HTML_STYLE.len() + 1024);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n");
    // No scripts or remote loads, even if the file is opened from disk.
    out.push_str(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n",
    );
    out.push_str("<title>");
    escape_html_into(&mut out, &header.title);
    out.push_str("</title>\n<style>");
    out.push_str(HTML_STYLE);
    out.push_str("</style>\n</head>\n<body>\n<main>\n<h1>");
    escape_html_into(&mut out, &header.title);
    out.push_str("</h1>\n<dl>");
    let row = |out: &mut String, k: &str, v: &str| {
        out.push_str("<dt>");
        out.push_str(k);
        out.push_str("</dt><dd>");
        escape_html_into(out, v);
        out.push_str("</dd>");
    };
    row(&mut out, "Provider", &header.provider_id);
    row(&mut out, "Session", &header.session_id);
    if let Some(dir) = &header.project_dir {
        row(&mut out, "Project", dir);
    }
    row(&mut out, "Messages", &messages.len().to_string());
    row(&mut out, "Exported", &header.exported_at);
    if mask {
        row(&mut out, "Secrets", "masked");
    }
    out.push_str("</dl>\n");
    for m in messages {
        let role = m.role.to_ascii_lowercase();
        let class = match role.as_str() {
            "user" => "user",
            "assistant" => "assistant",
            _ => "other",
        };
        let _ = write!(out, "<article class=\"{class}\"><header><strong>");
        escape_html_into(&mut out, &role_label(&m.role));
        out.push_str("</strong>");
        if let Some(ts) = format_ts(m.ts) {
            out.push_str("<time>");
            out.push_str(&ts);
            out.push_str("</time>");
        }
        out.push_str("</header><pre>");
        escape_html_into(&mut out, &text(&m.content, mask));
        out.push_str("</pre></article>\n");
    }
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

pub fn render(
    format: ExportFormat,
    header: &ExportHeader,
    messages: &[SessionMessage],
    mask: bool,
) -> String {
    match format {
        ExportFormat::Markdown => render_markdown(header, messages, mask),
        ExportFormat::Html => render_html(header, messages, mask),
    }
}

/// Read a session (path checked against the provider's roots by
/// `load_messages`), render it and write it to `dest`. Returns bytes written.
pub fn export_to_file(
    source_path: &str,
    header: &ExportHeader,
    format: ExportFormat,
    mask: bool,
    dest: &std::path::Path,
) -> Result<usize, crate::error::AppError> {
    let messages = super::load_messages(&header.provider_id, source_path)
        .map_err(crate::error::AppError::Message)?;
    let out = render(format, header, &messages, mask);
    crate::config::atomic_write(dest, out.as_bytes())?;
    Ok(out.len())
}

/// File name suggestion: `<provider>-<title slug>.<ext>`.
pub fn suggested_file_name(header: &ExportHeader, format: ExportFormat) -> String {
    let slug: String = header
        .title
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug: String = slug.chars().take(60).collect();
    let slug = if slug.is_empty() {
        header.session_id.chars().take(36).collect()
    } else {
        slug
    };
    format!("{}-{slug}.{}", header.provider_id, format.extension())
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;

//! Opt-in, privacy-preserving crash reports (SR-04).
//!
//! The panic hook appends entries to `crash.log` ([`crate::panic_hook`]).
//! This module turns the latest entries into a report with no paths, keys or
//! URLs:
//!
//! * **Copy diagnostics** (always available): a redacted Markdown block for a
//!   GitHub issue.
//! * **Upload** (off by default): when the user turned it on and configured
//!   an endpoint (self-hostable; nothing is sent anywhere by default), the
//!   UI first shows the exact JSON payload; [`send`] only accepts a payload
//!   that is a valid, fully redacted report and POSTs it verbatim.

use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

pub const REPORT_SCHEMA: &str = "cc-switch-crash/v1";
/// Crash entries included in a report (newest first).
const MAX_CRASHES: usize = 5;
/// Backtrace frames kept per crash.
const MAX_FRAMES: usize = 40;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrashEntry {
    pub timestamp: String,
    pub message: String,
    /// Source file name (no directories) and line.
    pub location: String,
    /// Function names of the backtrace, without file paths.
    pub frames: Vec<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrashReport {
    pub schema: String,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub crashes: Vec<CrashEntry>,
}

/// What the settings panel shows before anything is sent.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportPreview {
    /// The exact request body [`send`] will POST.
    pub payload: String,
    pub crash_count: u32,
    pub enabled: bool,
    pub endpoint: Option<String>,
}

fn patterns() -> &'static [(Regex, &'static str)] {
    static P: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    P.get_or_init(|| {
        [
            // URLs (any scheme) and bare host:port pairs.
            (r"(?i)\b[a-z][a-z0-9+.\-]*://[^\s<>]+", "<url>"),
            (r"(?i)\b(?:\d{1,3}\.){3}\d{1,3}(?::\d+)?\b", "<host>"),
            // Credentials.
            (r"(?i)\bbearer\s+[^\s<]+", "<redacted>"),
            (
                r"(?i)\b(api[_\-]?key|token|secret|password|passphrase|authorization)\b(\s*[=:]\s*)[^\s,;<]+",
                "$1$2<redacted>",
            ),
            (r"\bsk-[A-Za-z0-9_\-]{6,}", "<redacted>"),
            (r"\bgh[pousr]_[A-Za-z0-9]{10,}", "<redacted>"),
            (r"\bAIza[0-9A-Za-z_\-]{10,}", "<redacted>"),
            (r"\beyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+(?:\.[A-Za-z0-9_\-]+)?", "<redacted>"),
            (r"\bccs-(?:remote|secret)[A-Za-z0-9:_/\-]*", "<redacted>"),
            // E-mail addresses.
            (r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b", "<email>"),
            // Filesystem paths (Windows, UNC, Unix, ~).
            (r#"(?i)\b[a-z]:[\\/][^\s"'<>|]*"#, "<path>"),
            (r#"\\\\[^\s"'<>|]+"#, "<path>"),
            (r#"~[/\\][^\s"'<>|]*"#, "<path>"),
            (r#"(?:^|[\s"'(=])(/[^\s"'<>|:]+)"#, " <path>"),
            // Long opaque tokens (hex / base64 blobs).
            (r"\b[A-Fa-f0-9]{32,}\b", "<redacted>"),
            (r"[A-Za-z0-9+/_\-]{40,}={0,2}", "<redacted>"),
        ]
        .into_iter()
        .map(|(p, r)| (Regex::new(p).expect("valid redaction regex"), r))
        .collect()
    })
}

/// Remove paths, credentials, URLs and e-mail addresses from `text`.
pub fn redact_text(text: &str) -> String {
    let mut out = text.to_string();
    for (re, replacement) in patterns() {
        out = re.replace_all(&out, *replacement).into_owned();
    }
    out
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Parse `crash.log` (as written by the panic hook) into entries, oldest
/// first. Unknown sections are ignored.
pub fn parse_crash_log(text: &str) -> Vec<CrashEntry> {
    text.split("[CRASH REPORT] ")
        .skip(1)
        .map(|chunk| {
            let timestamp = chunk.lines().next().unwrap_or("").trim().to_string();
            let mut message = String::new();
            let mut file = String::new();
            let mut line_no = String::new();
            let mut frames = Vec::new();
            let mut section = "";
            let mut in_message = false;
            for line in chunk.lines() {
                let trimmed = line.trim();
                match trimmed {
                    "System Information" | "Error Details" | "Stack Trace (Backtrace)" => {
                        section = trimmed;
                        in_message = false;
                        continue;
                    }
                    _ => {}
                }
                if section == "Error Details" {
                    if let Some(m) = trimmed.strip_prefix("Message: ") {
                        message = m.to_string();
                        in_message = true;
                    } else if let Some(f) = trimmed.strip_prefix("Location: File: ") {
                        file = file_name(f).to_string();
                        in_message = false;
                    } else if trimmed.starts_with("Location: ") {
                        in_message = false;
                    } else if let Some(l) = trimmed.strip_prefix("Line: ") {
                        line_no = l.to_string();
                    } else if in_message && !trimmed.is_empty() && !trimmed.starts_with("---") {
                        message.push('\n');
                        message.push_str(trimmed);
                    }
                } else if section == "Stack Trace (Backtrace)" && frames.len() < MAX_FRAMES {
                    // Frames look like "  12: crate::module::function"; the
                    // following "at /path/file.rs:1:2" lines are dropped.
                    if let Some((idx, name)) = trimmed.split_once(": ") {
                        if idx.chars().all(|c| c.is_ascii_digit()) && !name.starts_with("at ") {
                            frames.push(name.to_string());
                        }
                    }
                }
            }
            let location = if file.is_empty() {
                "unknown".to_string()
            } else if line_no.is_empty() {
                file
            } else {
                format!("{file}:{line_no}")
            };
            CrashEntry {
                timestamp,
                message,
                location,
                frames,
            }
        })
        .collect()
}

fn redact_entry(e: CrashEntry) -> CrashEntry {
    CrashEntry {
        timestamp: redact_text(&e.timestamp),
        message: redact_text(&e.message),
        location: redact_text(&e.location),
        frames: e.frames.iter().map(|f| redact_text(f)).collect(),
    }
}

/// A redacted report of the newest crashes in `log`.
pub fn build_report(log: &str) -> CrashReport {
    let mut crashes = parse_crash_log(log);
    crashes.reverse();
    crashes.truncate(MAX_CRASHES);
    CrashReport {
        schema: REPORT_SCHEMA.to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        crashes: crashes.into_iter().map(redact_entry).collect(),
    }
}

/// The JSON body for `report` (pretty, so the preview is readable).
pub fn payload(report: &CrashReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_default()
}

/// Redacted Markdown for "Copy diagnostics".
pub fn diagnostics_text(report: &CrashReport, secure_storage: &str) -> String {
    let mut out = format!(
        "### CC Switch diagnostics\n\n- Version: {}\n- OS: {} ({})\n- Secure storage: {}\n- Crashes in crash.log: {}\n",
        report.app_version,
        report.os,
        report.arch,
        secure_storage,
        report.crashes.len()
    );
    if let Some(latest) = report.crashes.first() {
        out.push_str(&format!(
            "\n#### Latest crash ({})\n\n```\n{}\nat {}\n",
            latest.timestamp, latest.message, latest.location
        ));
        for f in latest.frames.iter().take(15) {
            out.push_str("  ");
            out.push_str(f);
            out.push('\n');
        }
        out.push_str("```\n");
    }
    out
}

/// Check the user-configured endpoint.
pub fn validate_endpoint(endpoint: &str) -> Result<url::Url, AppError> {
    let url = url::Url::parse(endpoint.trim()).map_err(|e| {
        AppError::localized(
            "crash_report.endpoint_invalid",
            format!("崩溃报告地址无效：{e}"),
            format!("Invalid crash report endpoint: {e}"),
        )
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(AppError::localized(
            "crash_report.endpoint_invalid",
            "崩溃报告地址必须是 http(s) URL",
            "The crash report endpoint must be an http(s) URL.",
        ));
    }
    Ok(url)
}

/// Make sure `payload` is a report this module produced: valid schema and
/// nothing left to redact. Returns it unchanged.
pub fn validate_payload(payload: &str) -> Result<CrashReport, AppError> {
    let report: CrashReport = serde_json::from_str(payload).map_err(|e| {
        AppError::localized(
            "crash_report.payload_invalid",
            format!("崩溃报告内容无效：{e}"),
            format!("Invalid crash report payload: {e}"),
        )
    })?;
    if report.schema != REPORT_SCHEMA || redact_text(payload) != payload {
        return Err(AppError::localized(
            "crash_report.payload_invalid",
            "崩溃报告包含未脱敏的数据",
            "The crash report contains data that is not redacted.",
        ));
    }
    Ok(report)
}

/// Whether uploading is turned on (off by default) and where to.
pub fn upload_target(settings: &crate::settings::AppSettings) -> Option<String> {
    if settings.crash_report_upload != Some(true) {
        return None;
    }
    settings
        .crash_report_endpoint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// POST the previewed `payload` verbatim to the configured endpoint.
pub async fn send(settings: &crate::settings::AppSettings, payload: &str) -> Result<(), AppError> {
    let endpoint = upload_target(settings).ok_or_else(|| {
        AppError::localized(
            "crash_report.disabled",
            "崩溃报告上传未开启，或未设置地址",
            "Crash report upload is off or has no endpoint.",
        )
    })?;
    let url = validate_endpoint(&endpoint)?;
    validate_payload(payload)?;
    let response = crate::proxy::http_client::get()
        .post(url)
        .header("content-type", "application/json")
        .timeout(Duration::from_secs(15))
        .body(payload.to_string())
        .send()
        .await
        .map_err(|e| AppError::Message(format!("crash report upload failed: {e}")))?;
    if !response.status().is_success() {
        return Err(AppError::HttpStatus {
            status: response.status().as_u16(),
            body: String::new(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_log() -> String {
        let bt = "   0: std::backtrace::Backtrace::force_capture\n             at /rustc/abc/library/std/src/backtrace.rs:312:13\n   1: cc_switch_lib::services::provider::ProviderService::switch\n             at /Users/alice/dev/cc-switch/src-tauri/src/services/provider/switch.rs:42:9\n   2: core::ops::function::FnOnce::call_once";
        let first = crate::panic_hook::format_crash_entry(
            "2026-11-01 10:00:00.000",
            "OS: macos (unix)\nWorking Dir: /Users/alice/dev",
            "old crash",
            "File: src/old.rs\n         Line: 1\n         Column: 1",
            bt,
        );
        let second = crate::panic_hook::format_crash_entry(
            "2026-11-30 12:34:56.789",
            "OS: linux (unix)\nWorking Dir: /home/bob/projects",
            "called `Result::unwrap()` on an `Err` value: request to https://api.corp.example/v1?key=abc failed for bob@example.com with Bearer sk-ant-api03-SECRETSECRET reading /home/bob/.claude/settings.json (C:\\Users\\Bob\\AppData\\x.json) api_key=sk-live-123456 token: ghp_abcdefghijklmnopqrstuvwxyz012345",
            "File: /home/bob/cc-switch/src-tauri/src/proxy/forwarder.rs\n         Line: 77\n         Column: 5",
            bt,
        );
        format!("{first}{second}")
    }

    #[test]
    fn crash_log_round_trips_through_the_parser() {
        let entries = parse_crash_log(&sample_log());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].message, "old crash");
        assert_eq!(entries[0].location, "old.rs:1");
        assert_eq!(entries[1].location, "forwarder.rs:77");
        assert_eq!(
            entries[1].frames,
            [
                "std::backtrace::Backtrace::force_capture",
                "cc_switch_lib::services::provider::ProviderService::switch",
                "core::ops::function::FnOnce::call_once",
            ]
        );
    }

    #[test]
    fn report_has_no_paths_keys_urls_or_emails() {
        let report = build_report(&sample_log());
        assert_eq!(report.crashes.len(), 2);
        assert_eq!(report.crashes[0].timestamp, "2026-11-30 12:34:56.789");
        let body = payload(&report);
        for leak in [
            "api.corp.example",
            "https://",
            "bob@example.com",
            "SECRETSECRET",
            "sk-live",
            "ghp_",
            "/home/bob",
            "/Users/alice",
            "C:\\\\Users",
            "settings.json",
            "Working Dir",
        ] {
            assert!(!body.contains(leak), "{leak} leaked:\n{body}");
        }
        assert!(body.contains("<url>") && body.contains("<redacted>") && body.contains("<path>"));
        assert!(body.contains("ProviderService::switch"), "frames are kept");
        // The payload passes the send-time check unchanged.
        assert_eq!(validate_payload(&body).unwrap(), report);
    }

    #[test]
    fn send_time_check_rejects_unredacted_or_foreign_payloads() {
        let mut report = build_report(&sample_log());
        report.crashes[0].message = "leaked /home/bob/secret.txt".into();
        assert!(validate_payload(&payload(&report)).is_err());
        assert!(validate_payload(r#"{"anything": "else"}"#).is_err());
        let mut report = build_report("");
        report.schema = "other".into();
        assert!(validate_payload(&payload(&report)).is_err());
    }

    #[test]
    fn upload_is_off_by_default() {
        let settings = crate::settings::AppSettings::default();
        assert_eq!(upload_target(&settings), None);
        let settings = crate::settings::AppSettings {
            crash_report_endpoint: Some("https://crash.example/report".into()),
            ..Default::default()
        };
        assert_eq!(
            upload_target(&settings),
            None,
            "endpoint alone is not opt-in"
        );
        let settings = crate::settings::AppSettings {
            crash_report_upload: Some(true),
            crash_report_endpoint: Some(" https://crash.example/report ".into()),
            ..Default::default()
        };
        assert_eq!(
            upload_target(&settings).as_deref(),
            Some("https://crash.example/report")
        );
        assert!(validate_endpoint("file:///etc/passwd").is_err());
        assert!(validate_endpoint("not a url").is_err());
    }

    #[tokio::test]
    async fn send_posts_exactly_the_previewed_payload() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = sock.read(&mut chunk).await.unwrap();
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let len: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if body.len() >= len {
                        sock.write_all(b"HTTP/1.1 204 No Content\r\ncontent-length: 0\r\n\r\n")
                            .await
                            .unwrap();
                        return body.to_string();
                    }
                }
                if n == 0 {
                    return String::new();
                }
            }
        });

        let preview = payload(&build_report(&sample_log()));
        let settings = crate::settings::AppSettings {
            crash_report_upload: Some(true),
            crash_report_endpoint: Some(format!("http://{addr}/report")),
            ..Default::default()
        };
        send(&settings, &preview).await.unwrap();
        assert_eq!(server.await.unwrap(), preview);

        // Off by default: nothing is sent.
        let err = send(&crate::settings::AppSettings::default(), &preview)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("off") || err.to_string().contains("未开启"));
    }

    #[test]
    fn diagnostics_are_redacted_markdown() {
        let report = build_report(&sample_log());
        let text = diagnostics_text(&report, "keychain");
        assert!(text.starts_with("### CC Switch diagnostics"));
        assert!(text.contains("Latest crash (2026-11-30 12:34:56.789)"));
        assert!(!text.contains("/home/bob") && !text.contains("SECRETSECRET"));
    }
}

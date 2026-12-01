pub mod providers;
pub mod redact;
pub mod terminal;
pub mod watcher;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use providers::{claude, codex, gemini, grokbuild, hermes, openclaw, opencode};

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub provider_id: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_command: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    /// 内容被截断时的原始字节数（SESS-04）；完整内容用 `get_session_message_full` 获取
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated_bytes: Option<usize>,
}

/// 单条消息返回给前端的最大字节数（SESS-04）。
pub const MAX_MESSAGE_PREVIEW_BYTES: usize = 32 * 1024;

/// 把超长消息截断到 `max` 字节（按字符边界），记录原始长度。
pub fn truncate_messages(messages: &mut [SessionMessage], max: usize) {
    for m in messages {
        if m.content.len() > max {
            let mut end = max;
            while !m.content.is_char_boundary(end) {
                end -= 1;
            }
            m.truncated_bytes = Some(m.content.len());
            m.content.truncate(end);
        }
    }
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionRequest {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionOutcome {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 某个会话来源扫描失败（SESS-07）。
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderScanIssue {
    pub provider_id: String,
    /// The scanner itself failed (panicked); its sessions are missing.
    pub error: Option<String>,
    /// Session files that could not be read or parsed and were skipped.
    pub skipped_files: u32,
}

/// 最近一次扫描的失败来源，供前端展示提示条。
static LAST_SCAN_ISSUES: std::sync::Mutex<Vec<ProviderScanIssue>> =
    std::sync::Mutex::new(Vec::new());

pub fn last_scan_issues() -> Vec<ProviderScanIssue> {
    LAST_SCAN_ISSUES
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "scanner panicked".to_string()
    }
}

/// 每个来源的会话磁盘占用（FEAT-04）
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionDiskUsage {
    pub provider_id: String,
    pub sessions: u64,
    pub bytes: u64,
}

/// 汇总会话文件大小（按来源）；非文件来源（如 SQLite 存储）只计数不计大小
pub fn summarize_disk_usage(sessions: &[SessionMeta]) -> Vec<SessionDiskUsage> {
    let mut by_provider: std::collections::BTreeMap<String, (u64, u64)> = Default::default();
    for session in sessions {
        let entry = by_provider
            .entry(session.provider_id.clone())
            .or_insert((0, 0));
        entry.0 += 1;
        if let Some(path) = session.source_path.as_deref() {
            if let Ok(meta) = std::fs::metadata(path) {
                if meta.is_file() {
                    entry.1 += meta.len();
                }
            }
        }
    }
    by_provider
        .into_iter()
        .map(|(provider_id, (sessions, bytes))| SessionDiskUsage {
            provider_id,
            sessions,
            bytes,
        })
        .collect()
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    type Scanner = fn() -> Vec<SessionMeta>;
    const SCANNERS: &[(&str, Scanner)] = &[
        ("codex", codex::scan_sessions),
        ("claude", claude::scan_sessions),
        ("opencode", opencode::scan_sessions),
        ("openclaw", openclaw::scan_sessions),
        ("gemini", gemini::scan_sessions),
        ("hermes", hermes::scan_sessions),
        ("grokbuild", grokbuild::scan_sessions),
    ];

    let mut issues = Vec::new();
    let mut sessions = Vec::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = SCANNERS
            .iter()
            .map(|(id, scan)| {
                let scan = *scan;
                (
                    *id,
                    s.spawn(move || {
                        providers::utils::take_skipped_files();
                        let found = scan();
                        (found, providers::utils::take_skipped_files())
                    }),
                )
            })
            .collect();
        for (id, handle) in handles {
            match handle.join() {
                Ok((found, skipped_files)) => {
                    sessions.extend(found);
                    if skipped_files > 0 {
                        log::warn!("[Sessions] {id}: 跳过 {skipped_files} 个无法解析的会话文件");
                        issues.push(ProviderScanIssue {
                            provider_id: id.to_string(),
                            error: None,
                            skipped_files,
                        });
                    }
                }
                Err(payload) => {
                    // 以前这里 unwrap_or_default 静默吞掉，用户只会看到该来源"没有会话"
                    let error = panic_message(payload);
                    log::warn!("[Sessions] 扫描 {id} 会话失败: {error}");
                    issues.push(ProviderScanIssue {
                        provider_id: id.to_string(),
                        error: Some(error),
                        skipped_files: 0,
                    });
                }
            }
        }
    });

    if let Ok(mut last) = LAST_SCAN_ISSUES.lock() {
        *last = issues;
    }

    sessions.sort_by(|a, b| {
        let a_ts = a.last_active_at.or(a.created_at).unwrap_or(0);
        let b_ts = b.last_active_at.or(b.created_at).unwrap_or(0);
        b_ts.cmp(&a_ts)
    });

    sessions
}

pub fn load_messages(provider_id: &str, source_path: &str) -> Result<Vec<SessionMessage>, String> {
    // SQLite sessions use a "sqlite:" prefixed source_path
    if provider_id == "opencode" && source_path.starts_with("sqlite:") {
        return opencode::load_messages_sqlite(source_path);
    }
    if provider_id == "hermes" && source_path.starts_with("sqlite:") {
        return hermes::load_messages_sqlite(source_path);
    }

    // 与删除相同：只允许读取 provider 根目录下的文件，防止任意文件读取（SESS-05）
    let roots = provider_roots(provider_id)?;
    let validated = validate_source_within_roots(Path::new(source_path), &roots)?;
    let path = validated.as_path();
    match provider_id {
        "codex" => codex::load_messages(path),
        "claude" => claude::load_messages(path),
        "opencode" => opencode::load_messages(path),
        "openclaw" => openclaw::load_messages(path),
        "gemini" => gemini::load_messages(path),
        "grokbuild" => grokbuild::load_messages(path),
        "hermes" => hermes::load_messages(path),
        _ => Err(format!("Unsupported provider: {provider_id}")),
    }
}

/// 一页会话消息（SESS-04）；`offset` 是本页第一条在整个会话中的序号。
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionMessagesPage {
    pub messages: Vec<SessionMessage>,
    pub offset: usize,
    pub has_more: bool,
}

/// 分页读取消息。Claude 会话按行流式读取、凑满一页即停止；其它来源整体解析后切片。
pub fn load_messages_page(
    provider_id: &str,
    source_path: &str,
    offset: usize,
    limit: usize,
) -> Result<SessionMessagesPage, String> {
    let limit = limit.max(1);
    if provider_id == "claude" {
        let roots = provider_roots(provider_id)?;
        let validated = validate_source_within_roots(Path::new(source_path), &roots)?;
        let (messages, has_more) = claude::load_messages_page(&validated, offset, limit)?;
        return Ok(SessionMessagesPage {
            messages,
            offset,
            has_more,
        });
    }
    let all = load_messages(provider_id, source_path)?;
    let has_more = all.len() > offset.saturating_add(limit);
    let messages = all.into_iter().skip(offset).take(limit).collect();
    Ok(SessionMessagesPage {
        messages,
        offset,
        has_more,
    })
}

/// 校验 source_path 位于某个已存在的 provider 根目录下，返回规范化路径
fn validate_source_within_roots(source_path: &Path, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let validated_source = canonicalize_existing_path(source_path, "session source")?;
    for root in roots.iter().filter(|r| r.exists()) {
        let validated_root = canonicalize_existing_path(root, "session root")?;
        if validated_source.starts_with(&validated_root) {
            return Ok(validated_source);
        }
    }
    Err(format!(
        "Session source path is outside provider roots: {}",
        source_path.display()
    ))
}

pub fn delete_session(
    provider_id: &str,
    session_id: &str,
    source_path: &str,
) -> Result<bool, String> {
    // SQLite sessions bypass the file-based deletion path
    if provider_id == "opencode" && source_path.starts_with("sqlite:") {
        return opencode::delete_session_sqlite(session_id, source_path);
    }
    if provider_id == "hermes" && source_path.starts_with("sqlite:") {
        return hermes::delete_session_sqlite(session_id, source_path);
    }

    let roots = provider_roots(provider_id)?;
    delete_session_with_roots(provider_id, session_id, Path::new(source_path), &roots)
}

pub fn delete_sessions(requests: &[DeleteSessionRequest]) -> Vec<DeleteSessionOutcome> {
    collect_delete_session_outcomes(requests, |request| {
        delete_session(
            &request.provider_id,
            &request.session_id,
            &request.source_path,
        )
    })
}

fn delete_session_with_roots(
    provider_id: &str,
    session_id: &str,
    source_path: &Path,
    roots: &[PathBuf],
) -> Result<bool, String> {
    let validated_source = canonicalize_existing_path(source_path, "session source")?;

    let mut saw_existing_root = false;
    for root in roots {
        if !root.exists() {
            continue;
        }

        saw_existing_root = true;
        let validated_root = canonicalize_existing_path(root, "session root")?;
        if validated_source.starts_with(&validated_root) {
            return match provider_id {
                "codex" => codex::delete_session(&validated_root, &validated_source, session_id),
                "claude" => claude::delete_session(&validated_root, &validated_source, session_id),
                "opencode" => {
                    opencode::delete_session(&validated_root, &validated_source, session_id)
                }
                "openclaw" => {
                    openclaw::delete_session(&validated_root, &validated_source, session_id)
                }
                "gemini" => gemini::delete_session(&validated_root, &validated_source, session_id),
                "grokbuild" => {
                    grokbuild::delete_session(&validated_root, &validated_source, session_id)
                }
                "hermes" => hermes::delete_session(&validated_root, &validated_source, session_id),
                _ => Err(format!("Unsupported provider: {provider_id}")),
            };
        }
    }

    if !saw_existing_root {
        return Err(format!(
            "Session root not found for provider {provider_id}: {}",
            roots
                .first()
                .map(|root| root.display().to_string())
                .unwrap_or_else(|| "<none>".to_string())
        ));
    }

    Err(format!(
        "Session source path is outside provider roots: {}",
        source_path.display()
    ))
}

fn provider_roots(provider_id: &str) -> Result<Vec<PathBuf>, String> {
    let roots = match provider_id {
        "codex" => codex::session_roots(),
        "claude" => vec![crate::config::get_claude_config_dir().join("projects")],
        "opencode" => vec![opencode::get_opencode_data_dir()],
        "openclaw" => vec![crate::openclaw_config::get_openclaw_dir().join("agents")],
        "gemini" => vec![crate::gemini_config::get_gemini_dir().join("tmp")],
        "grokbuild" => grokbuild::session_roots(),
        "hermes" => vec![crate::hermes_config::get_hermes_dir().join("sessions")],
        _ => return Err(format!("Unsupported provider: {provider_id}")),
    };

    Ok(roots)
}

fn canonicalize_existing_path(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.exists() {
        return Err(format!("{label} not found: {}", path.display()));
    }

    path.canonicalize()
        .map_err(|e| format!("Failed to resolve {label} {}: {e}", path.display()))
}

fn collect_delete_session_outcomes<F>(
    requests: &[DeleteSessionRequest],
    mut deleter: F,
) -> Vec<DeleteSessionOutcome>
where
    F: FnMut(&DeleteSessionRequest) -> Result<bool, String>,
{
    requests
        .iter()
        .map(|request| match deleter(request) {
            Ok(true) => DeleteSessionOutcome {
                provider_id: request.provider_id.clone(),
                session_id: request.session_id.clone(),
                source_path: request.source_path.clone(),
                success: true,
                error: None,
            },
            Ok(false) => DeleteSessionOutcome {
                provider_id: request.provider_id.clone(),
                session_id: request.session_id.clone(),
                source_path: request.source_path.clone(),
                success: false,
                error: Some("Session was not deleted".to_string()),
            },
            Err(error) => DeleteSessionOutcome {
                provider_id: request.provider_id.clone(),
                session_id: request.session_id.clone(),
                source_path: request.source_path.clone(),
                success: false,
                error: Some(error),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_codex_session(path: &Path, session_id: &str) {
        std::fs::write(
            path,
            format!(
                "{{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{session_id}\",\"cwd\":\"/tmp/project\"}}}}\n\
                 {{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":\"hello\"}}}}\n",
            ),
        )
        .expect("write source");
    }

    /// SESS-07: a corrupt session file is reported as "1 file skipped" for its
    /// provider; a valid session next to it is still listed.
    #[test]
    #[serial_test::serial]
    fn corrupt_session_file_is_reported_as_skipped() {
        let home = tempdir().expect("home");
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        let prev_cfg = std::env::var_os("CLAUDE_CONFIG_DIR");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::remove_var("CLAUDE_CONFIG_DIR");

        let project = crate::config::get_claude_config_dir()
            .join("projects")
            .join("-tmp-p");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            project.join("good.jsonl"),
            "{\"type\":\"user\",\"sessionId\":\"good\",\"cwd\":\"/tmp/p\",\"timestamp\":\"2026-03-06T21:50:12Z\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n",
        )
        .unwrap();
        std::fs::write(
            project.join("bad.jsonl"),
            "\u{0}\u{1}garbage\nnot json either\n",
        )
        .unwrap();

        let sessions = scan_sessions();
        let issues = last_scan_issues();

        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        if let Some(v) = prev_cfg {
            std::env::set_var("CLAUDE_CONFIG_DIR", v);
        }

        assert!(sessions
            .iter()
            .any(|s| s.provider_id == "claude" && s.session_id == "good"));
        let claude = issues
            .iter()
            .find(|i| i.provider_id == "claude")
            .expect("claude issue");
        assert_eq!(claude.skipped_files, 1);
        assert!(claude.error.is_none());
    }

    #[test]
    fn accepts_source_path_under_any_allowed_provider_root() {
        let active_root = tempdir().expect("active root");
        let archived_root = tempdir().expect("archived root");
        let source = archived_root.path().join("session.jsonl");
        write_codex_session(&source, "archived-session");

        let deleted = delete_session_with_roots(
            "codex",
            "archived-session",
            &source,
            &[
                active_root.path().to_path_buf(),
                archived_root.path().to_path_buf(),
            ],
        )
        .expect("delete archived session");

        assert!(deleted);
        assert!(!source.exists());
    }

    #[test]
    fn rejects_source_path_outside_provider_root() {
        let root = tempdir().expect("tempdir");
        let outside = tempdir().expect("tempdir");
        let source = outside.path().join("session.jsonl");
        std::fs::write(&source, "{}").expect("write source");

        let err =
            delete_session_with_roots("codex", "session-1", &source, &[root.path().to_path_buf()])
                .expect_err("expected outside-root path to be rejected");

        assert!(err.contains("outside provider roots"));
    }

    #[test]
    fn rejects_missing_source_path() {
        let root = tempdir().expect("tempdir");
        let missing = root.path().join("missing.jsonl");

        let err =
            delete_session_with_roots("codex", "session-1", &missing, &[root.path().to_path_buf()])
                .expect_err("expected missing source path to fail");

        assert!(err.contains("session source not found"));
    }

    #[test]
    fn batch_delete_collects_successes_and_failures_in_order() {
        let requests = vec![
            DeleteSessionRequest {
                provider_id: "codex".to_string(),
                session_id: "s1".to_string(),
                source_path: "/tmp/s1".to_string(),
            },
            DeleteSessionRequest {
                provider_id: "claude".to_string(),
                session_id: "s2".to_string(),
                source_path: "/tmp/s2".to_string(),
            },
            DeleteSessionRequest {
                provider_id: "gemini".to_string(),
                session_id: "s3".to_string(),
                source_path: "/tmp/s3".to_string(),
            },
        ];

        let outcomes = collect_delete_session_outcomes(&requests, |request| {
            match request.session_id.as_str() {
                "s1" => Ok(true),
                "s2" => Err("boom".to_string()),
                _ => Ok(false),
            }
        });

        assert_eq!(outcomes.len(), 3);
        assert!(outcomes[0].success);
        assert_eq!(outcomes[0].error, None);
        assert!(!outcomes[1].success);
        assert_eq!(outcomes[1].error.as_deref(), Some("boom"));
        assert!(!outcomes[2].success);
        assert_eq!(
            outcomes[2].error.as_deref(),
            Some("Session was not deleted")
        );
    }
}

#[cfg(test)]
mod truncate_tests {
    use super::*;

    #[test]
    fn long_messages_are_truncated_on_char_boundary() {
        let mut messages = vec![
            SessionMessage {
                role: "user".into(),
                content: "短".repeat(20_000),
                ts: None,
                truncated_bytes: None,
            },
            SessionMessage {
                role: "assistant".into(),
                content: "ok".into(),
                ts: None,
                truncated_bytes: None,
            },
        ];
        let original_len = messages[0].content.len();
        truncate_messages(&mut messages, MAX_MESSAGE_PREVIEW_BYTES);
        assert!(messages[0].content.len() <= MAX_MESSAGE_PREVIEW_BYTES);
        assert_eq!(messages[0].truncated_bytes, Some(original_len));
        assert!(messages[0].content.chars().all(|c| c == '短'));
        assert_eq!(messages[1].content, "ok");
        assert_eq!(messages[1].truncated_bytes, None);
    }
}

#[cfg(test)]
mod scan_issue_tests {
    #[test]
    fn panic_payloads_become_readable_messages() {
        assert_eq!(super::panic_message(Box::new("boom")), "boom");
        assert_eq!(super::panic_message(Box::new(String::from("bad"))), "bad");
        assert_eq!(super::panic_message(Box::new(7_u8)), "scanner panicked");
    }

    #[test]
    #[serial_test::serial]
    fn clean_scan_reports_no_issues() {
        let dir = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        let _ = super::scan_sessions();
        assert!(super::last_scan_issues().is_empty());
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

#[cfg(test)]
mod disk_usage_tests {
    use super::*;

    #[test]
    fn sums_file_sizes_per_provider() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jsonl");
        std::fs::write(&a, vec![0u8; 100]).unwrap();
        let meta = |provider: &str, path: Option<String>| SessionMeta {
            provider_id: provider.to_string(),
            session_id: "s".into(),
            title: None,
            summary: None,
            project_dir: None,
            created_at: None,
            last_active_at: None,
            source_path: path,
            resume_command: None,
        };
        let usage = summarize_disk_usage(&[
            meta("claude", Some(a.to_string_lossy().to_string())),
            meta("claude", Some("/definitely/missing.jsonl".into())),
            meta("opencode", Some("sqlite:1".into())),
        ]);
        assert_eq!(
            usage,
            vec![
                SessionDiskUsage {
                    provider_id: "claude".into(),
                    sessions: 2,
                    bytes: 100
                },
                SessionDiskUsage {
                    provider_id: "opencode".into(),
                    sessions: 1,
                    bytes: 0
                },
            ]
        );
    }
}

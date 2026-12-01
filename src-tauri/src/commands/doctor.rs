//! Doctor / diagnostics commands (UX-F6, LIVE-F4, PLAT-F1 – F6).

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::error::AppError;
use crate::services::doctor::{
    self, bundle, locations, logs, startup, DoctorFix, DoctorReport, DoctorSeverity,
};
use crate::store::AppState;

fn window_inputs(app: &AppHandle) -> (Option<startup::Rect>, bool, Vec<startup::Rect>) {
    let Some(window) = app.get_webview_window("main") else {
        return (None, false, Vec::new());
    };
    let visible = window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(false)
        && !window.is_maximized().unwrap_or(false);
    let rect = match (window.outer_position(), window.outer_size()) {
        (Ok(pos), Ok(size)) => Some(startup::Rect {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
        }),
        _ => None,
    };
    let monitors = window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| startup::Rect {
            x: m.position().x,
            y: m.position().y,
            width: m.size().width,
            height: m.size().height,
        })
        .collect();
    (rect, visible, monitors)
}

/// Build the full Doctor report.
pub(crate) async fn build_report(app: &AppHandle, state: &AppState) -> DoctorReport {
    let proxy_running = state.proxy_service.is_running().await;
    let takeover = state.proxy_service.get_takeover_status().await.ok();
    let db = state.db.clone();
    let (window, window_visible, monitors) = window_inputs(app);

    let blocking = tokio::task::spawn_blocking(move || {
        let locations = locations::collect_locations();
        let mut checks = locations::location_checks(&locations);
        let (env_conflicts, env_checks) = doctor::collect_env_checks();
        checks.extend(env_checks);

        let inputs = doctor::RuntimeInputs {
            proxy_running,
            takeover,
            claude_desktop: crate::claude_desktop_config::get_status(&db, proxy_running).ok(),
            openclaw_warnings: crate::openclaw_config::scan_openclaw_config_health()
                .unwrap_or_default(),
            unhealthy_providers: if proxy_running {
                doctor::unhealthy_providers(&db)
            } else {
                Vec::new()
            },
            session_scan_issues: crate::session_manager::last_scan_issues(),
            archived_plaintext_secrets: db
                .archived_plaintext_secrets()
                .into_iter()
                .map(|a| (a.file, a.secrets))
                .collect(),
            secret_storage: {
                let keychain_mode = db.secrets_in_keychain_enabled();
                let info = db.secrets.backend_info(keychain_mode);
                doctor::SecretStorageInputs {
                    keychain_mode,
                    backend: info.active,
                    file_path: info.file_path.map(|p| p.display().to_string()),
                    file_entries: info.file_entries,
                    file_error: info.file_error,
                }
            },
        };
        checks.extend(doctor::collect_runtime_checks(&inputs));

        let settings = crate::settings::get_settings();
        checks.extend(startup::startup_checks(&startup::StartupInputs {
            log_dir: crate::panic_hook::get_log_dir(),
            auto_launch_wanted: settings.launch_on_startup,
            auto_launch_registered: crate::auto_launch::is_auto_launch_enabled()
                .map_err(|e| e.to_string()),
            window,
            window_visible,
            monitors,
        }));
        (locations, checks, env_conflicts)
    })
    .await;

    let (locations, checks, env_conflicts) = blocking.unwrap_or_else(|e| {
        log::error!("[Doctor] checks panicked: {e}");
        (Vec::new(), Vec::new(), Vec::new())
    });
    DoctorReport {
        generated_at: chrono::Local::now().to_rfc3339(),
        overall: doctor::overall_severity(&checks),
        checks,
        locations,
        env_conflicts,
    }
}

/// Run every Doctor check (read-only).
#[tauri::command]
#[specta::specta]
pub async fn run_doctor(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DoctorReport, AppError> {
    Ok(build_report(&app, state.inner()).await)
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
}

/// The target must be one of the live files the Doctor inspects.
fn known_file(target: Option<&str>) -> Result<PathBuf, AppError> {
    let target = target.ok_or_else(|| AppError::from("missing target".to_string()))?;
    let path = PathBuf::from(target);
    if locations::known_files()
        .iter()
        .any(|known| same_path(known, &path))
    {
        Ok(path)
    } else {
        Err(AppError::from(format!(
            "not a config file managed by CC Switch: {target}"
        )))
    }
}

/// Folders "open folder" may open: config dirs, parents of live files, the log dir.
fn known_folder(target: Option<&str>) -> Result<PathBuf, AppError> {
    let target = target.ok_or_else(|| AppError::from("missing target".to_string()))?;
    let path = PathBuf::from(target);
    let mut allowed = locations::known_dirs();
    allowed.extend(
        locations::known_files()
            .iter()
            .filter_map(|f| f.parent().map(Path::to_path_buf)),
    );
    allowed.push(crate::panic_hook::get_log_dir());
    if let Some(found) = allowed.iter().find(|dir| same_path(dir, &path)) {
        return Ok(found.clone());
    }
    // A file target opens its folder.
    if let Ok(file) = known_file(Some(target)) {
        if let Some(parent) = file.parent() {
            return Ok(parent.to_path_buf());
        }
    }
    Err(AppError::from(format!("not a known folder: {target}")))
}

/// Apply one of the backend fixes. Returns an optional message (e.g. the
/// backup path). UI-side fixes (`startProxy`, `removeEnvVars`,
/// `reapplyProvider`, `openApp`) are rejected here.
#[tauri::command]
#[specta::specta]
pub async fn apply_doctor_fix(
    app: AppHandle,
    state: State<'_, AppState>,
    fix: DoctorFix,
    target: Option<String>,
) -> Result<Option<String>, AppError> {
    let target = target.as_deref();
    match fix {
        DoctorFix::Chmod600 => {
            let path = known_file(target)?;
            locations::chmod_600(&path).map_err(AppError::from)?;
            log::info!("[Doctor] chmod 600 {}", path.display());
            Ok(None)
        }
        DoctorFix::NormalizeText => {
            let path = known_file(target)?;
            let backup = locations::normalize_text_file(&path).map_err(AppError::from)?;
            log::info!("[Doctor] normalized {}", path.display());
            Ok(backup.map(|b| b.to_string_lossy().to_string()))
        }
        DoctorFix::OpenFile => {
            let path = known_file(target)?;
            app.opener()
                .open_path(path.to_string_lossy().to_string(), None::<String>)
                .map_err(|e| AppError::from(format!("open {}: {e}", path.display())))?;
            Ok(None)
        }
        DoctorFix::OpenFolder => {
            let path = known_folder(target)?;
            std::fs::create_dir_all(&path).map_err(|e| AppError::io(&path, e))?;
            app.opener()
                .open_path(path.to_string_lossy().to_string(), None::<String>)
                .map_err(|e| AppError::from(format!("open {}: {e}", path.display())))?;
            Ok(None)
        }
        DoctorFix::RepairAutoLaunch => {
            crate::auto_launch::enable_auto_launch()?;
            Ok(None)
        }
        DoctorFix::CenterWindow => {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| AppError::from("main window not found".to_string()))?;
            window
                .center()
                .map_err(|e| AppError::from(format!("center window: {e}")))?;
            Ok(None)
        }
        DoctorFix::ScrubBackups => {
            let db = state.db.clone();
            let report = tokio::task::spawn_blocking(move || db.scrub_backup_secrets())
                .await
                .map_err(|e| AppError::from(format!("scrub backups: {e}")))??;
            if let Some(first) = report.failures.first() {
                return Err(AppError::from(format!(
                    "{} file(s) not scrubbed; {}: {}",
                    report.failures.len(),
                    first.file,
                    first.error
                )));
            }
            Ok(None)
        }
        DoctorFix::StartProxy
        | DoctorFix::RemoveEnvVars
        | DoctorFix::ReapplyProvider
        | DoctorFix::OpenApp => Err(AppError::from(format!(
            "{fix:?} is handled by the UI, not by apply_doctor_fix"
        ))),
    }
}

/// Redacted, filtered tail of the app log (PLAT-F2).
#[tauri::command]
#[specta::specta]
pub async fn read_app_log(query: logs::LogQuery) -> Result<logs::LogTail, AppError> {
    tokio::task::spawn_blocking(move || logs::query_log(&crate::panic_hook::get_log_dir(), &query))
        .await
        .map_err(|e| AppError::from(format!("read log: {e}")))
}

fn db_user_version(db: &crate::database::Database) -> Option<i64> {
    let conn = db.conn.lock().ok()?;
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .ok()
}

/// Write a redacted diagnostics zip to `path` (PLAT-F1). `tool_versions` is
/// the tool version report the UI already holds (probing again would take
/// several seconds of network calls).
#[tauri::command]
#[specta::specta]
pub async fn export_diagnostics_bundle(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    tool_versions: Option<serde_json::Value>,
) -> Result<bundle::BundleSummary, AppError> {
    let report = build_report(&app, state.inner()).await;
    let db = state.db.clone();
    let out = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        let log_dir = crate::panic_hook::get_log_dir();
        let crash_dir = log_dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(crate::config::get_app_config_dir);
        let settings = serde_json::to_value(crate::settings::get_settings()).unwrap_or_default();
        let inputs = bundle::BundleInputs {
            log_dir,
            crash_dir,
            system: bundle::system_info(db_user_version(&db)),
            report: Some(report),
            settings,
            tool_versions,
        };
        bundle::write_bundle(&out, &inputs)
    })
    .await
    .map_err(|e| AppError::from(format!("export: {e}")))?
    .map_err(AppError::from)
}

/// Crash details for the recovery prompt (PLAT-F4).
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    /// Redacted tail of `crash.log` (last report).
    pub log_tail: Option<String>,
    /// Prefilled, redacted GitHub "new issue" URL.
    pub issue_url: String,
}

const ISSUE_BASE: &str = "https://github.com/farion1231/cc-switch/issues/new";
/// Keep the prefilled URL well under browser / GitHub limits.
const ISSUE_TAIL_CHARS: usize = 2500;

/// Last `max_chars` of `text`, starting on a line boundary.
fn tail_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - max_chars).collect();
    match tail.find('\n') {
        Some(pos) => tail[pos + 1..].to_string(),
        None => tail,
    }
}

/// Build the prefilled issue URL from a (redacted) summary and crash-log tail.
pub(crate) fn crash_issue_url(summary: &str, log_tail: Option<&str>) -> String {
    let first = summary.lines().next().unwrap_or("").trim();
    let title = format!("Crash: {}", first.chars().take(80).collect::<String>());
    let mut body = format!(
        "**Version:** {}\n**OS:** {} ({})\n\n**What were you doing when it crashed?**\n\n\n**Crash summary**\n```\n{}\n```\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        summary.trim(),
    );
    if let Some(tail) = log_tail {
        body.push_str(&format!(
            "\n**crash.log (tail)**\n```\n{}\n```\n",
            tail_chars(tail, ISSUE_TAIL_CHARS).trim_end()
        ));
    }
    let mut url = url::Url::parse(ISSUE_BASE).expect("valid issue URL");
    url.query_pairs_mut()
        .append_pair("title", &doctor::redact_text(&title))
        .append_pair("body", &doctor::redact_text(&body));
    url.to_string()
}

/// Redacted crash-log tail and a prefilled issue URL for `summary`.
#[tauri::command]
#[specta::specta]
pub async fn get_crash_report(summary: String) -> Result<CrashReport, AppError> {
    let summary = doctor::redact_text(&summary);
    let crash_log = crate::panic_hook::get_log_dir()
        .parent()
        .map(|d| d.join("crash.log"))
        .unwrap_or_else(|| crate::config::get_app_config_dir().join("crash.log"));
    let log_tail = logs::read_tail(&crash_log, 16 * 1024)
        .ok()
        .map(|(text, _)| doctor::redact_text(&text))
        .filter(|t| !t.trim().is_empty());
    Ok(CrashReport {
        issue_url: crash_issue_url(&summary, log_tail.as_deref()),
        log_tail,
    })
}

/// Mirror the overall health on the tray (PLAT-F3 / PLAT-F5). `summary` is a
/// short translated text; `None` / empty clears the badge.
#[tauri::command]
#[specta::specta]
pub async fn set_tray_health(
    app: AppHandle,
    level: DoctorSeverity,
    summary: Option<String>,
) -> Result<(), AppError> {
    crate::tray::set_tray_health(&app, level, summary);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_url_is_prefilled_and_redacted() {
        let url = crash_issue_url(
            "thread 'main' panicked at src/x.rs:1: key sk-ant-abcdefghijklmnopqrstuvwxyz\nmore",
            Some("frame 0\nAuthorization: Bearer abcdefghijklmnopqrstuvwxyz0123\n"),
        );
        assert!(url.starts_with(ISSUE_BASE));
        let parsed = url::Url::parse(&url).unwrap();
        let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert!(pairs["title"].starts_with("Crash: thread 'main' panicked"));
        assert!(pairs["body"].contains(env!("CARGO_PKG_VERSION")));
        assert!(pairs["body"].contains("crash.log (tail)"));
        assert!(!url.contains("abcdefghijklmnopqrstuvwxyz"), "{url}");
        assert!(!pairs["body"].contains("abcdefghijklmnopqrstuvwxyz"));
    }

    #[test]
    fn issue_url_tail_is_bounded() {
        let long = "line\n".repeat(5000);
        let url = crash_issue_url("boom", Some(&long));
        assert!(url.len() < 8000, "{}", url.len());
    }

    #[test]
    fn tail_chars_starts_on_a_line() {
        assert_eq!(tail_chars("abc", 10), "abc");
        assert_eq!(tail_chars("one\ntwo\nthree", 8), "three");
    }

    #[test]
    fn fixes_reject_unknown_paths() {
        assert!(known_file(None).is_err());
        assert!(known_file(Some("/etc/passwd")).is_err());
        assert!(known_folder(Some("/etc")).is_err());
    }
}

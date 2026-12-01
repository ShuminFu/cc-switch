//! Live-config safety features built on [`crate::live_write`]:
//! switch preview (LIVE-F1), external-edit detection (LIVE-F2) and the
//! live-config backup browser (LIVE-F3).

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::live_write::{self, ExternalState};
use crate::services::live_diff::{diff_file, LiveFileDiff};
use crate::services::provider::write_live_with_common_config;
use crate::services::{McpService, ProviderService};
use crate::store::AppState;

/// One live file CC Switch writes for an app
#[derive(Debug, Clone)]
pub struct LiveFileSpec {
    pub path: PathBuf,
    /// Report edits made outside CC Switch (off for files the CLI itself
    /// rewrites constantly, such as `~/.claude.json`)
    pub watch_external: bool,
}

fn spec(path: PathBuf, watch_external: bool) -> LiveFileSpec {
    LiveFileSpec {
        path,
        watch_external,
    }
}

/// The live files of an app, in display order
pub fn live_files_for_app(app: &AppType) -> Vec<LiveFileSpec> {
    match app {
        AppType::Claude => vec![
            spec(crate::config::get_claude_settings_path(), true),
            spec(crate::config::get_claude_mcp_path(), false),
        ],
        AppType::Codex => vec![
            spec(crate::codex_config::get_codex_config_path(), true),
            spec(crate::codex_config::get_codex_auth_path(), true),
        ],
        AppType::Gemini => vec![
            spec(crate::gemini_config::get_gemini_env_path(), true),
            spec(crate::gemini_config::get_gemini_settings_path(), true),
        ],
        AppType::GrokBuild => vec![spec(crate::grok_config::get_grok_config_path(), true)],
        AppType::OpenCode => vec![spec(
            crate::opencode_config::get_opencode_config_path(),
            true,
        )],
        AppType::OpenClaw => vec![spec(
            crate::openclaw_config::get_openclaw_config_path(),
            true,
        )],
        AppType::Hermes => vec![spec(crate::hermes_config::get_hermes_config_path(), true)],
        // Claude Desktop's profile paths are platform specific and owned by
        // its own status page.
        AppType::ClaudeDesktop => Vec::new(),
    }
}

/// Every live file of every app (used to scope the activity log to live configs)
pub fn all_live_files() -> Vec<PathBuf> {
    [
        AppType::Claude,
        AppType::Codex,
        AppType::Gemini,
        AppType::GrokBuild,
        AppType::OpenCode,
        AppType::OpenClaw,
        AppType::Hermes,
    ]
    .iter()
    .flat_map(live_files_for_app)
    .map(|s| s.path)
    .collect()
}

// ---------------------------------------------------------------------------
// LIVE-F2: external edits
// ---------------------------------------------------------------------------

/// A live file changed outside CC Switch since CC Switch last wrote it
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEdit {
    pub path: String,
    /// "modified" | "deleted"
    pub state: String,
    /// Redacted diff from what CC Switch wrote to what is on disk now
    pub diff: LiveFileDiff,
}

pub fn check_external_edits(app: &AppType) -> Vec<ExternalEdit> {
    live_files_for_app(app)
        .into_iter()
        .filter(|s| s.watch_external)
        .filter_map(|s| {
            let state = match live_write::external_state(&s.path) {
                ExternalState::Modified => "modified",
                ExternalState::Deleted => "deleted",
                ExternalState::Unknown | ExternalState::Unchanged => return None,
            };
            let last = live_write::last_written(&s.path);
            let current = fs::read(&s.path).ok();
            Some(ExternalEdit {
                path: s.path.display().to_string(),
                state: state.to_string(),
                diff: diff_file(&s.path, last.as_deref(), current.as_deref()),
            })
        })
        .collect()
}

/// "Keep": accept the files as they are now, without importing anything
pub fn acknowledge_external_edits(app: &AppType) {
    for s in live_files_for_app(app)
        .into_iter()
        .filter(|s| s.watch_external)
    {
        if matches!(
            live_write::external_state(&s.path),
            ExternalState::Modified | ExternalState::Deleted
        ) {
            live_write::acknowledge(&s.path);
        }
    }
}

fn takeover_active(state: &AppState, app: &AppType) -> bool {
    state
        .db
        .get_live_backup(app.as_str())
        .ok()
        .flatten()
        .is_some()
        || state
            .proxy_service
            .detect_takeover_in_live_config_for_app(app)
}

/// "Import": copy the edited live config into CC Switch, then accept it
pub fn import_external_edits(state: &AppState, app: &AppType) -> Result<(), AppError> {
    if takeover_active(state, app) {
        return Err(AppError::localized(
            "live.import_blocked_by_takeover",
            "代理接管期间 live 配置指向本地代理，无法导入，请先关闭接管",
            "The live config points at the local proxy while takeover is on; turn takeover off before importing",
        ));
    }
    if app.is_additive_mode() {
        crate::services::provider::import_additive_app_from_live(state.db.as_ref(), app)?;
    } else if !ProviderService::backfill_current_from_live(state, app)? {
        return Err(AppError::localized(
            "live.import_no_current_provider",
            "没有可导入到的当前供应商",
            "There is no current provider to import into",
        ));
    }
    acknowledge_external_edits(app);
    Ok(())
}

/// "Discard": rewrite the live files from the current provider (respects takeover)
pub async fn discard_external_edits(
    state: &AppState,
    app: &AppType,
) -> Result<Vec<ExternalEdit>, AppError> {
    ProviderService::sync_current_provider_for_app(state, app.clone()).await?;
    Ok(check_external_edits(app))
}

// ---------------------------------------------------------------------------
// LIVE-F1: switch preview
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SwitchPreview {
    /// "write": `files` lists what the switch would change.
    /// "takeover": proxy takeover owns the live files, the switch only changes
    /// the proxy target. "unsupported": no preview for this provider type.
    pub mode: String,
    pub files: Vec<LiveFileDiff>,
    /// Files edited outside CC Switch that the switch would overwrite
    pub external_edits: Vec<ExternalEdit>,
    /// The dry run failed; the real switch would most likely fail the same way
    pub error: Option<String>,
}

fn preview(
    mode: &str,
    files: Vec<LiveFileDiff>,
    app: &AppType,
    error: Option<String>,
) -> SwitchPreview {
    SwitchPreview {
        mode: mode.to_string(),
        files,
        external_edits: check_external_edits(app),
        error,
    }
}

/// Computes what switching `app` to provider `id` would write, without writing.
pub fn preview_switch(
    state: &AppState,
    app: &AppType,
    id: &str,
) -> Result<SwitchPreview, AppError> {
    let providers = state.db.get_all_providers(app.as_str())?;
    let provider = providers
        .get(id)
        .ok_or_else(|| AppError::NotFound(format!("供应商 {id} 不存在")))?
        .clone();

    if matches!(app, AppType::OpenCode)
        && matches!(provider.category.as_deref(), Some("omo") | Some("omo-slim"))
    {
        return Ok(preview("unsupported", Vec::new(), app, None));
    }
    if !matches!(app, AppType::ClaudeDesktop) && takeover_active(state, app) {
        return Ok(preview("takeover", Vec::new(), app, None));
    }

    let (result, captured) = live_write::dry_run(|| -> Result<(), AppError> {
        write_live_with_common_config(state.db.as_ref(), app, &provider)?;
        if matches!(app, AppType::Hermes) {
            let _ = crate::hermes_config::apply_switch_defaults(
                &provider.id,
                &provider.settings_config,
            );
        }
        // The real switch re-projects MCP servers afterwards (Codex/Grok keep
        // them in the same file as the provider config)
        let _ = McpService::sync_enabled_for_app(state, app);
        Ok(())
    });

    let app_dir = crate::config::get_app_config_dir();
    let files = captured
        .iter()
        .filter(|(path, _)| !path.starts_with(&app_dir))
        .map(|(path, next)| {
            let current = fs::read(path).ok();
            diff_file(path, current.as_deref(), next.as_deref())
        })
        .filter(|d| d.status != "unchanged")
        .collect();
    Ok(preview(
        "write",
        files,
        app,
        result.err().map(|e| e.to_string()),
    ))
}

// ---------------------------------------------------------------------------
// LIVE-F3: backup browser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LiveBackupEntry {
    /// Snapshot file name (opaque id)
    pub id: String,
    /// Unix epoch milliseconds
    pub created_at: i64,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LiveBackupFile {
    pub path: String,
    pub exists: bool,
    /// Newest first
    pub backups: Vec<LiveBackupEntry>,
}

fn snapshot_time_ms(name: &str, path: &Path) -> i64 {
    let stamp = name.split('-').next().unwrap_or_default();
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%S%3f")
        .map(|t| t.and_utc().timestamp_millis())
        .ok()
        .or_else(|| {
            fs::metadata(path)
                .and_then(|m| m.modified())
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).timestamp_millis())
        })
        .unwrap_or(0)
}

fn list_backups_for(path: &Path) -> Vec<LiveBackupEntry> {
    let dir = live_write::backup_dir_for(path);
    let mut entries: Vec<LiveBackupEntry> = fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    let name = p.file_name()?.to_str()?.to_string();
                    if !name.ends_with(".bak") {
                        return None;
                    }
                    Some(LiveBackupEntry {
                        created_at: snapshot_time_ms(&name, &p),
                        size: e.metadata().map(|m| m.len()).unwrap_or(0),
                        id: name,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    entries.sort_by(|a, b| b.id.cmp(&a.id));
    entries
}

pub fn list_live_backups(app: &AppType) -> Vec<LiveBackupFile> {
    live_files_for_app(app)
        .into_iter()
        .map(|s| LiveBackupFile {
            path: s.path.display().to_string(),
            exists: s.path.exists(),
            backups: list_backups_for(&s.path),
        })
        .collect()
}

/// Resolves a (path, backup id) pair coming from the UI. Only live files of
/// `app` and snapshot names inside that file's backup dir are accepted.
fn resolve_backup(app: &AppType, path: &str, id: &str) -> Result<(PathBuf, PathBuf), AppError> {
    let target = live_files_for_app(app)
        .into_iter()
        .map(|s| s.path)
        .find(|p| p.display().to_string() == path)
        .ok_or_else(|| {
            AppError::localized(
                "live.backup_unknown_file",
                "不是该应用的 live 配置文件",
                "Not a live config file of this app",
            )
        })?;
    let valid_id = id.ends_with(".bak")
        && !id.contains(['/', '\\'])
        && !id.contains("..")
        && !id.starts_with('.');
    let backup = live_write::backup_dir_for(&target).join(id);
    if !valid_id || !backup.is_file() {
        return Err(AppError::localized(
            "live.backup_not_found",
            "找不到该备份",
            "Backup not found",
        ));
    }
    Ok((target, backup))
}

/// Redacted diff of what restoring the backup would change in the current file
pub fn diff_live_backup(app: &AppType, path: &str, id: &str) -> Result<LiveFileDiff, AppError> {
    let (target, backup) = resolve_backup(app, path, id)?;
    let backup_bytes = fs::read(&backup).map_err(|e| AppError::io(&backup, e))?;
    let current = fs::read(&target).ok();
    Ok(diff_file(&target, current.as_deref(), Some(&backup_bytes)))
}

/// Restores a backup through the normal live write path (snapshot of the
/// current file first, atomic, 0600 for new files, verified)
pub fn restore_live_backup(app: &AppType, path: &str, id: &str) -> Result<(), AppError> {
    let (target, backup) = resolve_backup(app, path, id)?;
    let bytes = fs::read(&backup).map_err(|e| AppError::io(&backup, e))?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    crate::config::write_live_file(&target, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::provider::Provider;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    struct HomeGuard(Vec<(&'static str, Option<std::ffi::OsString>)>);
    impl Drop for HomeGuard {
        fn drop(&mut self) {
            for (k, v) in self.0.drain(..) {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }

    fn with_home<T>(f: impl FnOnce(&AppState, &Path) -> T) -> T {
        let temp = tempfile::tempdir().unwrap();
        let _guard = HomeGuard(
            ["CC_SWITCH_TEST_HOME", "HOME", "USERPROFILE"]
                .into_iter()
                .map(|k| (k, std::env::var_os(k)))
                .collect(),
        );
        for k in ["CC_SWITCH_TEST_HOME", "HOME", "USERPROFILE"] {
            std::env::set_var(k, temp.path());
        }
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        f(&state, temp.path())
    }

    fn claude_provider(id: &str, token: &str, url: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": token, "ANTHROPIC_BASE_URL": url}}),
            None,
        )
    }

    #[test]
    #[serial]
    fn preview_reports_changes_without_writing_and_redacts_secrets() {
        with_home(|state, _| {
            let a = claude_provider("a", "sk-aaaaaaaaaaaaaaaa", "https://a.example");
            let b = claude_provider("b", "sk-bbbbbbbbbbbbbbbb", "https://b.example");
            state.db.save_provider("claude", &a).unwrap();
            state.db.save_provider("claude", &b).unwrap();
            write_live_with_common_config(state.db.as_ref(), &AppType::Claude, &a).unwrap();
            let settings = crate::config::get_claude_settings_path();
            let before = fs::read(&settings).unwrap();

            let preview = preview_switch(state, &AppType::Claude, "b").unwrap();
            assert_eq!(preview.mode, "write");
            assert!(preview.error.is_none());
            let file = preview
                .files
                .iter()
                .find(|f| f.path == settings.display().to_string())
                .expect("settings.json in preview");
            assert_eq!(file.status, "modified");
            assert!(file.diff.contains("https://b.example"));
            assert!(!file.diff.contains("sk-bbbb") && !file.diff.contains("sk-aaaa"));
            assert_eq!(
                fs::read(&settings).unwrap(),
                before,
                "dry run must not write"
            );
            assert!(preview.external_edits.is_empty());
        });
    }

    #[test]
    #[serial]
    fn codex_preview_keeps_projected_mcp_servers() {
        use crate::test_util::BlockOnExt;
        with_home(|state, home| {
            fs::create_dir_all(home.join(".codex")).unwrap();
            let codex = |id: &str, url: &str| {
                Provider::with_id(
                    id.to_string(),
                    id.to_string(),
                    json!({
                        "auth": {"OPENAI_API_KEY": "sk-codex-000000000000"},
                        "config": format!(
                            "model_provider = \"custom\"\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"{url}\"\nwire_api = \"responses\"\n"
                        )
                    }),
                    None,
                )
            };
            state
                .db
                .save_provider("codex", &codex("a", "https://a.example"))
                .unwrap();
            state
                .db
                .save_provider("codex", &codex("b", "https://b.example"))
                .unwrap();
            let server = crate::app_config::McpServer {
                id: "fs".to_string(),
                name: "fs".to_string(),
                server: json!({"type": "stdio", "command": "npx", "args": ["fs"]}),
                apps: crate::app_config::McpApps {
                    codex: true,
                    ..Default::default()
                },
                description: None,
                homepage: None,
                docs: None,
                tags: vec![],
            };
            McpService::upsert_server(state, server).unwrap();
            ProviderService::switch(state, AppType::Codex, "a")
                .wait()
                .unwrap();
            let config_path = crate::codex_config::get_codex_config_path();
            assert!(fs::read_to_string(&config_path)
                .unwrap()
                .contains("[mcp_servers.fs]"));

            let preview = preview_switch(state, &AppType::Codex, "b").unwrap();
            let file = preview
                .files
                .iter()
                .find(|f| f.path == config_path.display().to_string())
                .expect("config.toml in preview");
            assert!(
                file.diff.contains("+base_url = \"https://b.example\""),
                "{}",
                file.diff
            );
            assert!(!file.diff.contains("-[mcp_servers"), "{}", file.diff);
        });
    }

    #[test]
    #[serial]
    fn external_edit_is_detected_kept_and_imported() {
        with_home(|state, _| {
            let a = claude_provider("a", "sk-aaaaaaaaaaaaaaaa", "https://a.example");
            state.db.save_provider("claude", &a).unwrap();
            state.db.set_current_provider("claude", "a").unwrap();
            write_live_with_common_config(state.db.as_ref(), &AppType::Claude, &a).unwrap();
            assert!(check_external_edits(&AppType::Claude).is_empty());

            let settings = crate::config::get_claude_settings_path();
            fs::write(
                &settings,
                r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-aaaaaaaaaaaaaaaa","ANTHROPIC_BASE_URL":"https://edited.example"}}"#,
            )
            .unwrap();
            let edits = check_external_edits(&AppType::Claude);
            assert_eq!(edits.len(), 1);
            assert_eq!(edits[0].state, "modified");
            assert!(edits[0].diff.diff.contains("edited.example"));
            assert!(!edits[0].diff.diff.contains("sk-aaaa"));

            // Preview of a switch lists the external edit too
            let preview = preview_switch(state, &AppType::Claude, "a").unwrap();
            assert_eq!(preview.external_edits.len(), 1);

            import_external_edits(state, &AppType::Claude).unwrap();
            assert!(check_external_edits(&AppType::Claude).is_empty());
            let saved = state.db.get_all_providers("claude").unwrap();
            assert_eq!(
                saved["a"].settings_config["env"]["ANTHROPIC_BASE_URL"],
                "https://edited.example"
            );

            fs::write(&settings, "{}").unwrap();
            assert_eq!(check_external_edits(&AppType::Claude).len(), 1);
            acknowledge_external_edits(&AppType::Claude);
            assert!(check_external_edits(&AppType::Claude).is_empty());
            assert_eq!(fs::read_to_string(&settings).unwrap(), "{}");
        });
    }

    #[test]
    #[serial]
    fn backups_list_diff_and_restore_through_live_write() {
        with_home(|_, _| {
            let settings = crate::config::get_claude_settings_path();
            crate::config::write_text_file(&settings, "{\"v\":1}").unwrap();
            crate::config::write_text_file(&settings, "{\"v\":2}").unwrap();
            let files = list_live_backups(&AppType::Claude);
            let file = files
                .iter()
                .find(|f| f.path == settings.display().to_string())
                .unwrap();
            assert!(file.exists);
            assert_eq!(file.backups.len(), 1);
            let id = file.backups[0].id.clone();
            assert!(file.backups[0].created_at > 0);

            let diff = diff_live_backup(&AppType::Claude, &file.path, &id).unwrap();
            assert_eq!(diff.status, "modified");
            restore_live_backup(&AppType::Claude, &file.path, &id).unwrap();
            assert_eq!(fs::read_to_string(&settings).unwrap(), "{\"v\":1}");
            // The pre-restore content was snapshotted, and the restore is not an external edit
            assert_eq!(list_backups_for(&settings).len(), 2);
            assert!(check_external_edits(&AppType::Claude).is_empty());

            assert!(restore_live_backup(&AppType::Claude, &file.path, "../x.bak").is_err());
            assert!(restore_live_backup(&AppType::Claude, "/etc/passwd", &id).is_err());
        });
    }

    #[test]
    #[serial]
    fn verify_after_write_refuses_broken_serialization() {
        with_home(|_, home| {
            let p = home.join(".codex").join("config.toml");
            crate::config::write_text_file(&p, "model = \"a\"\n").unwrap();
            let err = crate::config::write_text_file(&p, "model = \n").unwrap_err();
            assert!(
                err.to_string().contains("does not parse") || err.to_string().contains("无法解析")
            );
            assert_eq!(fs::read_to_string(&p).unwrap(), "model = \"a\"\n");
        });
    }
}

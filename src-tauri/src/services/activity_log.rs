//! Activity log with revert (UX-F7).
//!
//! Config-changing actions (switch, provider edits, proxy takeover, project
//! apply, MCP toggles, backup restores) are recorded with:
//! - the live files they wrote, each with the pre-write snapshot taken by
//!   [`crate::config::write_live_file`] (from [`crate::live_write::journal_since`]);
//! - an optional typed inverse operation (switch back, toggle back).
//!
//! Reverting always goes through the normal write paths: inverse operations call
//! the same services as the UI, and file restores go through `write_live_file`
//! (snapshot, atomic write, verify). A file restore refuses to overwrite a file
//! that changed after the action unless the user confirms.
//!
//! The log is device-local (`<app config dir>/activity-log.json`, 0600): it
//! references local snapshot files, so it is deliberately not stored in the
//! synced database. It holds no secrets: only ids, names, paths and hashes.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::live_write;
use crate::services::{McpService, ProviderService};
use crate::store::AppState;

const MAX_ENTRIES: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityFile {
    pub path: String,
    /// Snapshot holding the content before the action (absent when the file
    /// did not exist or was empty)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    pub existed_before: bool,
    /// SHA-256 of the content the action wrote
    pub after_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RevertOp {
    /// Switch `app` back to `provider_id`
    #[serde(rename_all = "camelCase")]
    SwitchProvider { app: String, provider_id: String },
    /// Turn proxy takeover of `app` on/off
    #[serde(rename_all = "camelCase")]
    ProxyTakeover { app: String, enabled: bool },
    /// Enable/disable an MCP server for `app`
    #[serde(rename_all = "camelCase")]
    McpToggle {
        server_id: String,
        app: String,
        enabled: bool,
    },
    /// Restore the entry's files from their snapshots
    RestoreFiles,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    /// Unix epoch milliseconds
    pub timestamp: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// "switch" | "providerAdd" | "providerEdit" | "providerDelete" | "takeover"
    /// | "profileApply" | "mcpToggle" | "backupRestore" | "externalDiscard" | "revert"
    pub action: String,
    /// Non-secret description (provider / server / project names)
    pub summary: String,
    #[serde(default)]
    pub files: Vec<ActivityFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revert: Option<RevertOp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RevertOutcome {
    /// "reverted" | "conflict"
    pub status: String,
    /// Files changed after the action (only with status "conflict")
    pub conflicts: Vec<String>,
    /// Files that could not be restored (created by the action, or snapshot gone)
    pub skipped: Vec<String>,
}

static LOG_LOCK: Mutex<()> = Mutex::new(());

fn log_path() -> PathBuf {
    crate::config::get_app_config_dir().join("activity-log.json")
}

fn load() -> Vec<ActivityEntry> {
    fs::read(log_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(entries: &[ActivityEntry]) -> Result<(), AppError> {
    let json =
        serde_json::to_vec_pretty(entries).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_secret(&log_path(), &json)
}

/// Starts recording an action: pass the result to [`record`] afterwards
pub fn begin() -> u64 {
    live_write::journal_seq()
}

/// Records a finished action. Failures are logged, never returned: the action
/// itself already succeeded.
pub fn record(
    seq: u64,
    app: Option<&AppType>,
    action: &str,
    summary: impl Into<String>,
    revert: Option<RevertOp>,
) {
    let known = crate::services::live_config::all_live_files();
    let files: Vec<ActivityFile> = live_write::journal_since(seq)
        .into_iter()
        .filter(|e| known.contains(&e.path))
        .map(|e| ActivityFile {
            path: e.path.display().to_string(),
            backup: e.backup.map(|b| b.display().to_string()),
            existed_before: e.existed_before,
            after_hash: e.after_hash,
        })
        .collect();
    let revert = match revert {
        Some(RevertOp::RestoreFiles) if !files.iter().any(|f| f.backup.is_some()) => None,
        other => other,
    };
    let entry = ActivityEntry {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp: chrono::Utc::now().timestamp_millis(),
        app: app.map(|a| a.as_str().to_string()),
        action: action.to_string(),
        summary: summary.into(),
        files,
        revert,
        reverted_at: None,
    };
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load();
    entries.insert(0, entry);
    entries.truncate(MAX_ENTRIES);
    if let Err(e) = save(&entries) {
        log::warn!("写入活动日志失败: {e}");
    }
}

/// Newest first
pub fn list(limit: Option<usize>) -> Vec<ActivityEntry> {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load();
    if let Some(limit) = limit {
        entries.truncate(limit);
    }
    entries
}

fn provider_name(state: &AppState, app: &AppType, id: &str) -> String {
    state
        .db
        .get_all_providers(app.as_str())
        .ok()
        .and_then(|p| p.get(id).map(|p| p.name.clone()))
        .unwrap_or_else(|| id.to_string())
}

/// Provider switch with activity logging (used by the command, tray, deep links)
pub async fn switch_provider_logged(
    state: &AppState,
    app: AppType,
    id: &str,
) -> Result<crate::services::SwitchResult, AppError> {
    let previous = crate::settings::get_effective_current_provider(&state.db, &app)
        .ok()
        .flatten();
    let seq = begin();
    let result = ProviderService::switch(state, app.clone(), id).await?;
    let to_name = provider_name(state, &app, id);
    let (summary, revert) = match previous.filter(|p| p != id && !app.is_additive_mode()) {
        Some(prev) => (
            format!("{} → {to_name}", provider_name(state, &app, &prev)),
            Some(RevertOp::SwitchProvider {
                app: app.as_str().to_string(),
                provider_id: prev,
            }),
        ),
        None => (to_name, Some(RevertOp::RestoreFiles)),
    };
    record(seq, Some(&app), "switch", summary, revert);
    Ok(result)
}

fn file_hash(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|b| live_write::sha256_hex(&b))
}

fn restore_files(entry: &ActivityEntry, force: bool) -> Result<RevertOutcome, AppError> {
    let conflicts: Vec<String> = entry
        .files
        .iter()
        .filter(|f| file_hash(Path::new(&f.path)).as_deref() != Some(f.after_hash.as_str()))
        .map(|f| f.path.clone())
        .collect();
    if !conflicts.is_empty() && !force {
        return Ok(RevertOutcome {
            status: "conflict".to_string(),
            conflicts,
            skipped: Vec::new(),
        });
    }
    let mut skipped = Vec::new();
    for file in &entry.files {
        let target = Path::new(&file.path);
        let Some(bytes) = file.backup.as_deref().and_then(|b| fs::read(b).ok()) else {
            // Files the action created are left in place: deleting is never
            // done implicitly.
            skipped.push(file.path.clone());
            continue;
        };
        crate::config::write_live_file(target, &bytes)?;
    }
    Ok(RevertOutcome {
        status: "reverted".to_string(),
        conflicts: Vec::new(),
        skipped,
    })
}

fn not_revertible() -> AppError {
    AppError::localized(
        "activity.not_revertible",
        "该操作无法撤销",
        "This action cannot be reverted",
    )
}

/// Reverts an entry through the normal write paths.
///
/// File restores report `conflict` (and change nothing) when a file changed
/// after the action, unless `force` is set.
pub async fn revert(state: &AppState, id: &str, force: bool) -> Result<RevertOutcome, AppError> {
    let entry = list(None)
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| AppError::NotFound(format!("activity {id}")))?;
    if entry.reverted_at.is_some() {
        return Err(not_revertible());
    }
    let op = entry.revert.clone().ok_or_else(not_revertible)?;
    let seq = begin();
    let (outcome, summary, app) = match &op {
        RevertOp::SwitchProvider { app, provider_id } => {
            let app_type: AppType = app.parse()?;
            ProviderService::switch(state, app_type.clone(), provider_id).await?;
            let name = provider_name(state, &app_type, provider_id);
            (reverted(), name, Some(app_type))
        }
        RevertOp::ProxyTakeover { app, enabled } => {
            let app_type: AppType = app.parse()?;
            state
                .proxy_service
                .set_takeover_for_app(app, *enabled)
                .await
                .map_err(AppError::Message)?;
            (reverted(), entry.summary.clone(), Some(app_type))
        }
        RevertOp::McpToggle {
            server_id,
            app,
            enabled,
        } => {
            let app_type: AppType = app.parse()?;
            McpService::toggle_app(state, server_id, app_type.clone(), *enabled)?;
            (reverted(), entry.summary.clone(), Some(app_type))
        }
        RevertOp::RestoreFiles => {
            let outcome = restore_files(&entry, force)?;
            if outcome.status == "conflict" {
                return Ok(outcome);
            }
            let app = entry.app.as_deref().and_then(|a| a.parse::<AppType>().ok());
            (outcome, entry.summary.clone(), app)
        }
    };

    {
        let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = load();
        if let Some(e) = entries.iter_mut().find(|e| e.id == id) {
            e.reverted_at = Some(chrono::Utc::now().timestamp_millis());
        }
        save(&entries)?;
    }
    record(
        seq,
        app.as_ref(),
        "revert",
        summary,
        Some(RevertOp::RestoreFiles),
    );
    Ok(outcome)
}

fn reverted() -> RevertOutcome {
    RevertOutcome {
        status: "reverted".to_string(),
        conflicts: Vec::new(),
        skipped: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::provider::Provider;
    use crate::test_util::BlockOnExt;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    fn with_home<T>(f: impl FnOnce(&AppState) -> T) -> T {
        let temp = tempfile::tempdir().unwrap();
        let keys = ["CC_SWITCH_TEST_HOME", "HOME", "USERPROFILE"];
        let saved: Vec<_> = keys.iter().map(|k| (*k, std::env::var_os(k))).collect();
        for k in keys {
            std::env::set_var(k, temp.path());
        }
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let out = f(&state);
        for (k, v) in saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        out
    }

    fn provider(id: &str, url: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            format!("P-{id}"),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-test-000000000", "ANTHROPIC_BASE_URL": url}}),
            None,
        )
    }

    #[test]
    #[serial]
    fn switch_is_logged_and_reverted_by_switching_back() {
        with_home(|state| {
            state
                .db
                .save_provider("claude", &provider("a", "https://a"))
                .unwrap();
            state
                .db
                .save_provider("claude", &provider("b", "https://b"))
                .unwrap();
            ProviderService::switch(state, AppType::Claude, "a")
                .wait()
                .unwrap();
            switch_provider_logged(state, AppType::Claude, "b")
                .wait()
                .unwrap();

            let entries = list(None);
            let entry = &entries[0];
            assert_eq!(entry.action, "switch");
            assert_eq!(entry.summary, "P-a → P-b");
            assert!(!entry.files.is_empty());
            assert_eq!(
                entry.revert,
                Some(RevertOp::SwitchProvider {
                    app: "claude".into(),
                    provider_id: "a".into()
                })
            );
            let log_text = fs::read_to_string(log_path()).unwrap();
            assert!(
                !log_text.contains("sk-test"),
                "log must not contain secrets"
            );

            let outcome = revert(state, &entry.id, false).wait().unwrap();
            assert_eq!(outcome.status, "reverted");
            assert_eq!(
                crate::settings::get_effective_current_provider(&state.db, &AppType::Claude)
                    .unwrap()
                    .as_deref(),
                Some("a")
            );
            let entries = list(None);
            assert_eq!(entries[0].action, "revert");
            assert!(entries[1].reverted_at.is_some());
            assert!(revert(state, &entries[1].id, false).wait().is_err());
        });
    }

    #[test]
    #[serial]
    fn restore_files_detects_conflicts_and_restores_snapshot() {
        with_home(|_| {
            let settings = crate::config::get_claude_settings_path();
            crate::config::write_text_file(&settings, "{\"v\":1}").unwrap();
            let seq = begin();
            crate::config::write_text_file(&settings, "{\"v\":2}").unwrap();
            record(
                seq,
                Some(&AppType::Claude),
                "providerEdit",
                "x",
                Some(RevertOp::RestoreFiles),
            );
            let entry = list(Some(1)).remove(0);
            assert_eq!(entry.revert, Some(RevertOp::RestoreFiles));

            fs::write(&settings, "{\"v\":3}").unwrap();
            let outcome = revert(
                &AppState::new(Arc::new(Database::memory().unwrap())),
                &entry.id,
                false,
            )
            .wait()
            .unwrap();
            assert_eq!(outcome.status, "conflict");
            assert_eq!(fs::read_to_string(&settings).unwrap(), "{\"v\":3}");

            let state = AppState::new(Arc::new(Database::memory().unwrap()));
            let outcome = revert(&state, &entry.id, true).wait().unwrap();
            assert_eq!(outcome.status, "reverted");
            assert_eq!(fs::read_to_string(&settings).unwrap(), "{\"v\":1}");
        });
    }

    #[test]
    #[serial]
    fn action_without_snapshots_is_not_revertible() {
        with_home(|_| {
            let seq = begin();
            record(seq, None, "providerEdit", "x", Some(RevertOp::RestoreFiles));
            assert!(list(Some(1))[0].revert.is_none());
        });
    }
}

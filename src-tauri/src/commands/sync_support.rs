use std::collections::BTreeMap;
use std::path::PathBuf;

use indexmap::{IndexMap, IndexSet};
use serde::Serialize;
use serde_json::{json, Value};

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::services::McpService;
use crate::settings::{self, SyncedLiveIds};
use crate::store::AppState;

/// 导入 / 云同步下载 / 备份恢复之后，把数据库状态重新投影到各应用的 live 配置。
///
/// 使用应用托管的 [`AppState`]（而不是新建一个），以共享正在运行的代理服务与切换锁。
fn run_post_import_sync(state: &AppState) -> Result<(), AppError> {
    // live 同步失败（已按应用聚合）也要重载设置，再把同步错误交给调用方作为警告
    let sync_result = ProviderService::sync_current_to_live(state);
    settings::reload_settings()?;
    sync_result
}

/// Live-config entries cc-switch manages, recorded right before a backup
/// restore, SQL import or cloud download replaces the database.
///
/// Projecting the new database only writes what it contains: MCP servers and
/// additive-app providers (OpenCode, OpenClaw, Hermes) that the restored data
/// no longer has would stay active in the live files. [`run_post_restore_sync`]
/// removes them by comparing against this record (CCS-146, CCS-205).
pub(crate) struct PreRestoreState {
    mcp_servers: Result<IndexMap<String, McpServer>, String>,
    additive_providers: Result<Vec<(AppType, String)>, String>,
}

impl PreRestoreState {
    pub(crate) fn capture(state: &AppState) -> Self {
        Self {
            mcp_servers: McpService::get_all_servers(state).map_err(|e| e.to_string()),
            additive_providers: ProviderService::managed_additive_provider_ids(state)
                .map_err(|e| e.to_string()),
        }
    }
}

/// Which of the entries a restore dropped [`run_post_restore_sync`] removes
/// from the live configs (CCS-205 follow-up).
pub(crate) enum LiveCleanup {
    /// `.db` backup restore: the user picked a complete earlier state, so
    /// every entry the restored database no longer has goes.
    AllDropped,
    /// SQL import: a category the imported data has no rows for (no MCP
    /// servers, or no providers for an app) counts as not included and is
    /// left alone.
    IncludedCategories,
    /// Cloud download: only entries the snapshot this device last synced had.
    /// The others never came from the remote (e.g. servers this device
    /// imported from its own live configs). `synced` is `None` before the
    /// first sync with this remote, which removes nothing. Unlike an import, a
    /// snapshot is the remote's whole state: a category it has no rows for
    /// was emptied on another device, so deleting the last MCP server (or an
    /// app's last provider) there removes it here too (CCS-205 follow-up).
    /// Except for an additive app the uploading client predates (by
    /// `snapshot_schema`, the schema version the snapshot was exported at):
    /// its snapshots have no rows for the app whatever its user did.
    SyncedBefore {
        synced: Option<SyncedLiveIds>,
        snapshot_schema: i32,
    },
}

impl LiveCleanup {
    /// Whether restored data without MCP servers means they were all deleted:
    /// yes for a backup or a snapshot, as every client exports them, but not
    /// for an SQL import, which may leave the category out.
    fn applies_no_mcp_servers(&self) -> bool {
        !matches!(self, Self::IncludedCategories)
    }

    /// Whether restored data without providers for additive `app` means they
    /// were all deleted.
    fn applies_no_providers(&self, app: &AppType) -> bool {
        match self {
            Self::AllDropped => true,
            Self::IncludedCategories => false,
            Self::SyncedBefore {
                snapshot_schema, ..
            } => first_schema_with_providers_of(app).is_some_and(|first| *snapshot_schema >= first),
        }
    }

    fn allows_mcp(&self, id: &str) -> bool {
        match self {
            Self::AllDropped | Self::IncludedCategories => true,
            Self::SyncedBefore { synced, .. } => synced
                .as_ref()
                .is_some_and(|synced| synced.mcp_servers.iter().any(|s| s == id)),
        }
    }

    fn allows_provider(&self, app: &AppType, id: &str) -> bool {
        match self {
            Self::AllDropped | Self::IncludedCategories => true,
            Self::SyncedBefore { synced, .. } => synced.as_ref().is_some_and(|synced| {
                synced
                    .providers
                    .get(app.as_str())
                    .is_some_and(|ids| ids.iter().any(|s| s == id))
            }),
        }
    }
}

/// The first database schema version of the clients that manage providers
/// of additive `app`, so whose exports can hold them (CCS-205 follow-up).
fn first_schema_with_providers_of(app: &AppType) -> Option<i32> {
    match app {
        // The v3 -> v4 migration added OpenCode (3.10.0).
        AppType::OpenCode => Some(4),
        // OpenClaw (3.11.0) came without a migration, and 3.10.3 already had
        // v5, so only exports from v6 (3.12.0) on are sure to know it.
        AppType::OpenClaw => Some(6),
        // The v9 -> v10 migration added Hermes (3.14.0).
        AppType::Hermes => Some(10),
        _ => None,
    }
}

/// What the cleanup after a restore removed from the live configs, returned
/// to the UI as `liveCleanup` (CCS-205 follow-up).
#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LiveCleanupReport {
    /// Removed MCP server ids.
    pub mcp_servers: Vec<String>,
    /// Removed provider ids per additive app (`opencode`, `openclaw`, `hermes`).
    pub providers: BTreeMap<String, Vec<String>>,
    /// Backups of the live files, taken before anything was removed.
    pub backups: Vec<String>,
}

impl LiveCleanupReport {
    fn is_empty(&self) -> bool {
        self.mcp_servers.is_empty() && self.providers.is_empty() && self.backups.is_empty()
    }
}

/// The live file the cleanup edits for `app`: path, backup extension and the
/// extensions pruned with it (see [`crate::config::create_live_config_backup`]).
fn live_config_file(app: &AppType) -> Option<(PathBuf, &'static str, &'static [&'static str])> {
    Some(match app {
        AppType::Claude => (crate::config::get_claude_mcp_path(), "json", &["json"]),
        AppType::Codex => (
            crate::codex_config::get_codex_config_path(),
            "toml",
            &["toml"],
        ),
        AppType::Gemini => (
            crate::gemini_config::get_gemini_settings_path(),
            "json",
            &["json"],
        ),
        AppType::GrokBuild => (
            crate::grok_config::get_grok_config_path(),
            "toml",
            &["toml"],
        ),
        AppType::OpenCode => (
            crate::opencode_config::get_opencode_config_path(),
            "json",
            &["json"],
        ),
        AppType::OpenClaw => (
            crate::openclaw_config::get_openclaw_config_path(),
            "json5",
            &["json5", "json"],
        ),
        AppType::Hermes => (
            crate::hermes_config::get_hermes_config_path(),
            "yaml",
            &["yaml", "yml"],
        ),
        AppType::ClaudeDesktop => return None,
    })
}

/// Back up the existing live files of `apps` under
/// `<app config dir>/backups/<app>/`. Returns the backup paths.
fn back_up_live_files(apps: &IndexSet<AppType>) -> Result<Vec<String>, String> {
    let mut backups = Vec::new();
    for app in apps {
        let Some((path, ext, prune_exts)) = live_config_file(app) else {
            continue;
        };
        if !path.exists() {
            continue;
        }
        let backup = std::fs::read_to_string(&path)
            .map_err(|e| AppError::io(&path, e))
            .and_then(|source| {
                crate::config::create_live_config_backup(app.as_str(), ext, prune_exts, &source)
            })
            .map_err(|err| format!("{}: {err}", path.display()))?;
        backups.push(backup.display().to_string());
    }
    Ok(backups)
}

/// Shared tail of every restore path (backup restore, SQL import, WebDAV and
/// S3 download): project the new database into the live configs, then remove
/// the MCP servers and additive-app providers that `before` had, the database
/// no longer has and `cleanup` allows, after backing up the live files they
/// are in. Best-effort: every failure, including one to read the state before
/// the restore, ends up in the returned error, which callers report as a
/// warning because the restore itself already succeeded.
pub(crate) fn run_post_restore_sync(
    state: &AppState,
    before: PreRestoreState,
    cleanup: LiveCleanup,
) -> (LiveCleanupReport, Result<(), AppError>) {
    let mut failures: Vec<String> = Vec::new();
    if let Err(err) = run_post_import_sync(state) {
        failures.push(err.to_string());
    }
    // Dropped by the restore but left in the live configs by `cleanup`: their
    // whole category is missing from the restored data, or (download) they
    // were not synced from this remote.
    let mut kept_category_missing: Vec<String> = Vec::new();
    let mut kept_not_synced: Vec<String> = Vec::new();

    let mut dropped_mcp: Vec<McpServer> = Vec::new();
    let mcp = before.mcp_servers.and_then(|mcp_before| {
        let mcp_after = McpService::get_all_servers(state).map_err(|e| e.to_string())?;
        Ok((mcp_before, mcp_after))
    });
    match mcp {
        Ok((mcp_before, mcp_after)) => {
            let category_included = !mcp_after.is_empty() || cleanup.applies_no_mcp_servers();
            for (id, server) in mcp_before {
                if mcp_after.contains_key(&id) {
                    continue;
                }
                if !category_included {
                    kept_category_missing.push(format!("MCP {id}"));
                } else if cleanup.allows_mcp(&id) {
                    dropped_mcp.push(server);
                } else {
                    kept_not_synced.push(format!("MCP {id}"));
                }
            }
        }
        Err(err) => failures.push(format!("MCP: {err}")),
    }

    let mut dropped_providers: Vec<(AppType, String)> = Vec::new();
    match before.additive_providers {
        Ok(ids) => {
            // Additive apps the restored data has no providers for, where
            // that does not mean they were deleted.
            let empty_apps: Vec<AppType> = AppType::all()
                .filter(AppType::is_additive_mode)
                .filter(|app| {
                    !cleanup.applies_no_providers(app)
                        && !matches!(
                            state.db.get_all_providers(app.as_str()),
                            Ok(rows) if !rows.is_empty()
                        )
                })
                .collect();
            for (app, id) in ids {
                match state.db.get_provider_by_id(&id, app.as_str()) {
                    Ok(Some(_)) => continue,
                    Ok(None) => {}
                    Err(err) => {
                        failures.push(format!("{} {id}: {err}", app.as_str()));
                        continue;
                    }
                }
                if empty_apps.contains(&app) {
                    kept_category_missing.push(format!("{} {id}", app.as_str()));
                } else if cleanup.allows_provider(&app, &id) {
                    dropped_providers.push((app, id));
                } else {
                    kept_not_synced.push(format!("{} {id}", app.as_str()));
                }
            }
        }
        Err(err) => failures.push(err),
    }
    if !kept_category_missing.is_empty() {
        log::info!(
            "[Restore] the restored data has no entries of their category (an import, or a snapshot from a client that predates the app), so these stay in the live configs: {}",
            kept_category_missing.join(", ")
        );
    }
    if !kept_not_synced.is_empty() {
        log::info!(
            "[Restore] not synced from this remote, so these stay in the live configs: {}",
            kept_not_synced.join(", ")
        );
    }

    let mut report = LiveCleanupReport::default();
    if !dropped_mcp.is_empty() || !dropped_providers.is_empty() {
        // Every live file a removal may edit. OpenCode and Hermes keep disabled
        // servers, so a removal can edit them even where a server is not enabled.
        let mut apps: IndexSet<AppType> = IndexSet::new();
        for server in &dropped_mcp {
            apps.extend(server.apps.enabled_apps());
        }
        if !dropped_mcp.is_empty() {
            apps.extend(
                crate::mcp::targets()
                    .iter()
                    .filter(|target| target.keeps_disabled_entries())
                    .map(|target| target.app()),
            );
        }
        apps.extend(dropped_providers.iter().map(|(app, _)| app.clone()));

        match back_up_live_files(&apps) {
            Ok(backups) => report.backups = backups,
            Err(err) => {
                // Nothing is removed without a backup.
                let ids: Vec<&str> = dropped_mcp
                    .iter()
                    .map(|server| server.id.as_str())
                    .chain(dropped_providers.iter().map(|(_, id)| id.as_str()))
                    .collect();
                failures.push(format!(
                    "live config backup failed, kept {}: {err}",
                    ids.join(", ")
                ));
                dropped_mcp.clear();
                dropped_providers.clear();
            }
        }
    }

    for server in &dropped_mcp {
        match McpService::remove_server_from_live(state, server) {
            Ok(()) => report.mcp_servers.push(server.id.clone()),
            Err(err) => failures.push(format!("MCP {}: {err}", server.id)),
        }
    }
    for (app, id) in dropped_providers {
        match ProviderService::remove_additive_provider_from_live(&app, &id) {
            Ok(()) => report
                .providers
                .entry(app.as_str().to_string())
                .or_default()
                .push(id),
            Err(err) => failures.push(format!("{} {id}: {err}", app.as_str())),
        }
    }

    let result = if failures.is_empty() {
        Ok(())
    } else {
        Err(AppError::Message(failures.join("; ")))
    };
    (report, result)
}

/// Add `report` to a command result as `liveCleanup` unless it is empty.
pub(crate) fn attach_live_cleanup(mut value: Value, report: &LiveCleanupReport) -> Value {
    if report.is_empty() {
        return value;
    }
    if let (Some(obj), Ok(report)) = (value.as_object_mut(), serde_json::to_value(report)) {
        obj.insert("liveCleanup".to_string(), report);
    }
    value
}

fn post_sync_warning<E: std::fmt::Display>(err: E) -> String {
    AppError::localized(
        "sync.post_operation_sync_failed",
        format!("后置同步状态失败: {err}"),
        format!("Post-operation synchronization failed: {err}"),
    )
    .to_string()
}

pub(crate) fn post_sync_warning_from_result(
    result: Result<Result<(), AppError>, String>,
) -> Option<String> {
    match result {
        Ok(Ok(())) => None,
        Ok(Err(err)) => Some(post_sync_warning(err)),
        Err(err) => Some(post_sync_warning(err)),
    }
}

pub(crate) fn attach_warning(mut value: Value, warning: Option<String>) -> Value {
    if let Some(message) = warning {
        if let Some(obj) = value.as_object_mut() {
            obj.insert("warning".to_string(), Value::String(message));
        }
    }
    value
}

pub(crate) fn success_payload_with_warning(backup_id: String, warning: Option<String>) -> Value {
    attach_warning(
        json!({
            "success": true,
            "message": "SQL imported successfully",
            "backupId": backup_id
        }),
        warning,
    )
}

#[cfg(test)]
mod tests {
    use super::{attach_warning, post_sync_warning_from_result};
    use serde_json::json;

    #[test]
    #[serial_test::serial]
    fn run_post_import_sync_reloads_settings_even_when_live_sync_fails() {
        use crate::app_config::AppType;
        use crate::provider::Provider;
        use std::sync::Arc;

        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().unwrap();
        let db = Arc::new(crate::Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        // Gemini current provider without GEMINI_API_KEY: its live sync fails
        db.save_provider(
            "gemini",
            &Provider::with_id(
                "nokey".into(),
                "No key".into(),
                json!({
                    "env": { "GOOGLE_GEMINI_BASE_URL": "https://relay.example" },
                    "config": {}
                }),
                None,
            ),
        )
        .unwrap();
        db.set_current_provider("gemini", "nokey").unwrap();

        // 磁盘上的设置（例如刚恢复的备份）与内存不同：必须被重新加载
        let settings_dir = home.path().join(".cc-switch");
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("settings.json"),
            r#"{ "currentProviderClaude": "from-disk" }"#,
        )
        .unwrap();

        let err = super::run_post_import_sync(&state).expect_err("gemini sync fails");
        assert!(err.to_string().contains("gemini"), "{err}");
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Claude).as_deref(),
            Some("from-disk")
        );
    }

    #[test]
    fn post_sync_warning_from_result_returns_none_on_success() {
        let warning = post_sync_warning_from_result(Ok(Ok(())));
        assert!(warning.is_none());
    }

    #[test]
    fn post_sync_warning_from_result_returns_some_on_sync_error() {
        let warning =
            post_sync_warning_from_result(Ok(Err(crate::error::AppError::Config("boom".into()))));
        assert!(warning.is_some());
    }

    #[tokio::test]
    async fn post_sync_warning_from_result_returns_some_on_join_error() {
        let handle = tokio::spawn(async move {
            panic!("forced join error");
        });
        let join_err = handle.await.expect_err("task should panic");
        let warning = post_sync_warning_from_result(Err(join_err.to_string()));
        assert!(warning.is_some());
    }

    #[test]
    fn attach_warning_adds_warning_without_dropping_existing_fields() {
        let payload = json!({ "status": "downloaded" });
        let updated = attach_warning(payload, Some("post sync warning".to_string()));
        assert_eq!(
            updated.get("status").and_then(|v| v.as_str()),
            Some("downloaded")
        );
        assert_eq!(
            updated.get("warning").and_then(|v| v.as_str()),
            Some("post sync warning")
        );
    }
}

/// CCS-205: every restore path (SQL import, .db restore, WebDAV and S3
/// download) removes the MCP servers and additive-app providers that the
/// restored data no longer has, within the limits of its [`LiveCleanup`], after
/// backing up the live files, and reports what it removed.
#[cfg(test)]
mod restore_cleanup_tests {
    use super::*;
    use crate::provider::Provider;
    use crate::test_support::{fake_object_store, loopback, TestHome};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    const KEPT_MCP: &str = "kept-mcp";
    const DROPPED_MCP: &str = "dropped-mcp";
    const KEPT_PROVIDER: &str = "kept-oc";
    const DROPPED_PROVIDER: &str = "dropped-oc";

    fn prepare_home(home: &TestHome) {
        crate::settings::reload_settings().expect("reload settings");
        std::fs::create_dir_all(home.path().join(".claude")).expect("claude dir");
        std::fs::create_dir_all(home.path().join(".config").join("opencode"))
            .expect("opencode dir");
    }

    fn new_state(home: &TestHome) -> AppState {
        prepare_home(home);
        AppState::new(Arc::new(crate::Database::memory().expect("db")))
    }

    fn claude_mcp_server(id: &str) -> McpServer {
        McpServer::imported(
            id,
            json!({ "type": "stdio", "command": "echo" }),
            &AppType::Claude,
        )
    }

    fn opencode_provider(id: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            format!("Provider {id}"),
            json!({
                "npm": "@ai-sdk/openai-compatible",
                "name": format!("Provider {id}"),
                "options": { "baseURL": "https://api.example.com/v1", "apiKey": "k" },
                "models": { "gpt-4o": { "name": "GPT-4o" } }
            }),
            None,
        )
    }

    /// An MCP server enabled for Claude and an OpenCode provider, both live.
    fn add_entries(state: &AppState, mcp_id: &str, provider_id: &str) {
        McpService::upsert_server(state, claude_mcp_server(mcp_id)).expect("add MCP server");
        ProviderService::add(
            state,
            AppType::OpenCode,
            opencode_provider(provider_id),
            true,
        )
        .expect("add OpenCode provider");
    }

    /// The same entries in a database only, as another device has them.
    fn save_db_entries(db: &crate::Database, mcp_id: &str, provider_id: &str) {
        db.save_mcp_server(&claude_mcp_server(mcp_id))
            .expect("save MCP server");
        db.save_provider("opencode", &opencode_provider(provider_id))
            .expect("save provider");
    }

    fn live_ids(path: &Path, field: &str) -> Vec<String> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or_default();
        let mut ids: Vec<String> = value[field]
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        ids.sort();
        ids
    }

    fn live_claude_mcp_ids() -> Vec<String> {
        live_ids(&crate::config::get_claude_mcp_path(), "mcpServers")
    }

    fn live_opencode_provider_ids() -> Vec<String> {
        live_ids(
            &crate::opencode_config::get_opencode_config_path(),
            "provider",
        )
    }

    fn hermes_provider(id: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            format!("Provider {id}"),
            json!({
                "api": "openai-chat",
                "base_url": "https://api.example.com/v1",
                "api_key": "k",
                "models": { "gpt-4o": { "name": "GPT-4o" } }
            }),
            None,
        )
    }

    fn live_hermes_provider_ids() -> Vec<String> {
        let mut ids: Vec<String> = crate::hermes_config::get_providers()
            .expect("read Hermes config")
            .keys()
            .cloned()
            .collect();
        ids.sort();
        ids
    }

    fn assert_both_entries_live() {
        assert_eq!(live_claude_mcp_ids(), vec![DROPPED_MCP, KEPT_MCP]);
        assert_eq!(
            live_opencode_provider_ids(),
            vec![DROPPED_PROVIDER, KEPT_PROVIDER]
        );
    }

    /// Only the kept entries are live, and `result` reports the dropped ones
    /// as removed, with a backup of each live file holding them.
    fn assert_only_kept_entries_live(result: &Value) {
        assert!(
            result.get("warning").is_none(),
            "unexpected warning: {result}"
        );
        assert_eq!(live_claude_mcp_ids(), vec![KEPT_MCP]);
        assert_eq!(live_opencode_provider_ids(), vec![KEPT_PROVIDER]);
        let cleanup = &result["liveCleanup"];
        assert_eq!(cleanup["mcpServers"], json!([DROPPED_MCP]), "{result}");
        assert_eq!(
            cleanup["providers"],
            json!({ "opencode": [DROPPED_PROVIDER] }),
            "{result}"
        );
        assert_backup_holds(result, "claude", DROPPED_MCP);
        assert_backup_holds(result, "opencode", DROPPED_PROVIDER);
    }

    /// `result` lists a backup of `app`'s live file that contains `id`.
    fn assert_backup_holds(result: &Value, app: &str, id: &str) {
        let dir = crate::config::get_app_config_dir()
            .join("backups")
            .join(app);
        let backup = result["liveCleanup"]["backups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|path| Path::new(path).starts_with(&dir))
            .unwrap_or_else(|| panic!("no {app} backup in {result}"));
        let text = std::fs::read_to_string(backup).expect("read backup");
        assert!(text.contains(id), "{app} backup lacks {id}");
    }

    /// Export the kept entries, then add the ones the import will drop.
    fn sql_export_without_dropped_entries(home: &TestHome, state: &AppState) -> std::path::PathBuf {
        add_entries(state, KEPT_MCP, KEPT_PROVIDER);
        let sql_path = home.path().join("export.sql");
        state.db.export_sql(&sql_path).expect("export");
        add_entries(state, DROPPED_MCP, DROPPED_PROVIDER);
        assert_both_entries_live();
        sql_path
    }

    /// This device has both entries live and imports an export of `other`.
    fn import_export_of(home: &TestHome, state: &AppState, other: &crate::Database) -> Value {
        add_entries(state, KEPT_MCP, KEPT_PROVIDER);
        add_entries(state, DROPPED_MCP, DROPPED_PROVIDER);
        assert_both_entries_live();
        let sql_path = home.path().join("other.sql");
        other.export_sql(&sql_path).expect("export");
        let result =
            crate::commands::import_sql_and_resync(state, &sql_path).expect("import succeeds");
        assert!(
            result.get("warning").is_none(),
            "unexpected warning: {result}"
        );
        result
    }

    fn webdav_settings(base_url: String) -> crate::settings::WebDavSyncSettings {
        let mut settings = crate::settings::WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            ..Default::default()
        };
        settings.normalize();
        settings
    }

    /// A download applies an emptied provider category only for apps with a
    /// known first schema (CCS-205 follow-up); a new additive app needs one.
    #[test]
    fn every_additive_app_has_the_first_schema_that_manages_it() {
        for app in AppType::all().filter(AppType::is_additive_mode) {
            let first = first_schema_with_providers_of(&app);
            assert!(
                first.is_some_and(|version| version <= crate::database::SCHEMA_VERSION),
                "{}: {first:?}",
                app.as_str()
            );
        }
    }

    #[test]
    fn every_app_the_cleanup_edits_has_a_live_file_to_back_up() {
        let apps = crate::mcp::targets()
            .iter()
            .map(|target| target.app())
            .chain(AppType::all().filter(AppType::is_additive_mode));
        for app in apps {
            assert!(live_config_file(&app).is_some(), "{}", app.as_str());
        }
    }

    #[test]
    #[serial_test::serial]
    fn sql_import_removes_entries_the_import_dropped() {
        let home = TestHome::new();
        let state = new_state(&home);
        let sql_path = sql_export_without_dropped_entries(&home, &state);

        let result =
            crate::commands::import_sql_and_resync(&state, &sql_path).expect("import succeeds");
        assert_eq!(result["success"], true);
        assert_only_kept_entries_live(&result);
    }

    #[test]
    #[serial_test::serial]
    fn sql_import_reports_failed_cleanup_in_the_warning() {
        let home = TestHome::new();
        let state = new_state(&home);
        let sql_path = sql_export_without_dropped_entries(&home, &state);
        // Both live files become unreadable, so neither entry can be removed.
        std::fs::write(crate::config::get_claude_mcp_path(), "{ not json").unwrap();
        std::fs::write(
            crate::opencode_config::get_opencode_config_path(),
            "{ not json",
        )
        .unwrap();

        let result = crate::commands::import_sql_and_resync(&state, &sql_path)
            .expect("the import itself succeeds");
        let warning = result["warning"].as_str().expect("warning");
        assert!(warning.contains(DROPPED_MCP), "{warning}");
        assert!(warning.contains(DROPPED_PROVIDER), "{warning}");
    }

    #[test]
    #[serial_test::serial]
    fn sql_import_removes_nothing_when_the_live_files_cannot_be_backed_up() {
        let home = TestHome::new();
        let state = new_state(&home);
        let sql_path = sql_export_without_dropped_entries(&home, &state);
        // A file where the Claude backup directory goes.
        let backups = crate::config::get_app_config_dir().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("claude"), "not a directory").unwrap();

        let result = crate::commands::import_sql_and_resync(&state, &sql_path)
            .expect("the import itself succeeds");
        let warning = result["warning"].as_str().expect("warning");
        assert!(warning.contains(DROPPED_MCP), "{warning}");
        assert!(warning.contains(DROPPED_PROVIDER), "{warning}");
        assert!(result.get("liveCleanup").is_none(), "{result}");
        assert_both_entries_live();
    }

    /// Case (b): an import without MCP servers is not a request to delete them.
    #[test]
    #[serial_test::serial]
    fn sql_import_without_mcp_servers_keeps_the_live_ones() {
        let home = TestHome::new();
        let state = new_state(&home);
        let other = crate::Database::memory().expect("db");
        other
            .save_provider("opencode", &opencode_provider(KEPT_PROVIDER))
            .expect("save provider");

        let result = import_export_of(&home, &state, &other);
        assert_eq!(live_claude_mcp_ids(), vec![DROPPED_MCP, KEPT_MCP]);
        assert_eq!(live_opencode_provider_ids(), vec![KEPT_PROVIDER]);
        assert_eq!(result["liveCleanup"]["mcpServers"], json!([]), "{result}");
        assert_eq!(
            result["liveCleanup"]["providers"],
            json!({ "opencode": [DROPPED_PROVIDER] }),
            "{result}"
        );
    }

    #[test]
    #[serial_test::serial]
    fn sql_import_without_providers_for_an_app_keeps_its_live_ones() {
        let home = TestHome::new();
        let state = new_state(&home);
        let other = crate::Database::memory().expect("db");
        other
            .save_mcp_server(&claude_mcp_server(KEPT_MCP))
            .expect("save MCP server");

        let result = import_export_of(&home, &state, &other);
        assert_eq!(live_claude_mcp_ids(), vec![KEPT_MCP]);
        assert_eq!(
            live_opencode_provider_ids(),
            vec![DROPPED_PROVIDER, KEPT_PROVIDER]
        );
        assert_eq!(result["liveCleanup"]["mcpServers"], json!([DROPPED_MCP]));
        assert_eq!(result["liveCleanup"]["providers"], json!({}), "{result}");
    }

    /// CCS-230 follow-up: SQL import and .db restore replace the skill rows
    /// only while holding the skill mutation lock, and release it before the
    /// live re-sync, which takes it again.
    #[test]
    #[serial_test::serial]
    fn sql_import_and_db_restore_wait_for_the_skill_lock() {
        use crate::services::skill::SkillService;
        use std::time::Duration;

        let home = TestHome::new();
        prepare_home(&home);
        let state = AppState::new(Arc::new(crate::Database::init().expect("file db")));
        add_entries(&state, KEPT_MCP, KEPT_PROVIDER);
        let sql_path = home.path().join("export.sql");
        state.db.export_sql(&sql_path).expect("export");
        let backup = state
            .db
            .backup_database_file()
            .expect("backup")
            .expect("db file exists");
        let filename = backup.file_name().unwrap().to_string_lossy().to_string();

        type Restore = Box<dyn FnOnce(&AppState) -> Result<Value, AppError> + Send>;
        let restores: Vec<(&str, Restore)> = vec![
            (
                "SQL import",
                Box::new(move |state| crate::commands::import_sql_and_resync(state, &sql_path)),
            ),
            (
                ".db restore",
                Box::new(move |state| {
                    crate::commands::restore_db_backup_and_resync(state, &filename)
                }),
            ),
        ];
        for (name, restore) in restores {
            // Added after the export and the backup: the restore drops it.
            state
                .db
                .save_provider("opencode", &opencode_provider(DROPPED_PROVIDER))
                .expect("save provider");
            let guard = SkillService::lock_mutations();
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let worker_state = state.clone();
            let worker = std::thread::spawn(move || {
                let _ = done_tx.send(restore(&worker_state).map(|_| ()));
            });
            std::thread::sleep(Duration::from_millis(300));
            let replaced_while_locked = state
                .db
                .get_provider_by_id(DROPPED_PROVIDER, "opencode")
                .expect("read provider")
                .is_none();
            drop(guard);
            let result = done_rx
                .recv_timeout(Duration::from_secs(30))
                .unwrap_or_else(|_| panic!("{name} finishes once the lock is released"));
            worker.join().expect("worker thread");

            assert!(
                !replaced_while_locked,
                "{name} replaced the data while locked"
            );
            result.unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(
                state
                    .db
                    .get_provider_by_id(DROPPED_PROVIDER, "opencode")
                    .expect("read provider")
                    .is_none(),
                "{name} replaced the data"
            );
        }
    }

    /// Case (c): restoring an older backup still removes what was added since,
    /// but backs the live files up first and reports the removed entries.
    #[test]
    #[serial_test::serial]
    fn db_restore_backs_up_and_reports_the_entries_it_removes() {
        let home = TestHome::new();
        prepare_home(&home);
        let state = AppState::new(Arc::new(crate::Database::init().expect("file db")));
        add_entries(&state, KEPT_MCP, KEPT_PROVIDER);
        let backup = state
            .db
            .backup_database_file()
            .expect("backup")
            .expect("db file exists");
        let filename = backup.file_name().unwrap().to_string_lossy().to_string();
        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        assert_both_entries_live();

        let result = crate::commands::restore_db_backup_and_resync(&state, &filename)
            .expect("restore succeeds");
        assert_only_kept_entries_live(&result);
    }

    /// Case (a): a first download keeps what this device has of its own; later
    /// downloads remove only entries the snapshot it last synced had.
    #[tokio::test]
    #[serial_test::serial]
    async fn download_removes_only_entries_this_device_synced_before() {
        const OWN_MCP: &str = "own-mcp";
        const OWN_PROVIDER: &str = "own-oc";
        const NEXT_MCP: &str = "next-mcp";
        const NEXT_PROVIDER: &str = "next-oc";

        let home = TestHome::new();
        let _no_proxy = loopback::ensure_no_proxy_for_loopback();
        let store = Arc::new(Mutex::new(fake_object_store::State::default()));
        let (base_url, server) =
            fake_object_store::spawn(fake_object_store::Conditional::Supported, store).await;
        let settings = webdav_settings(base_url);
        let state = new_state(&home);
        // This device's own entries, e.g. imported from its live configs.
        add_entries(&state, OWN_MCP, OWN_PROVIDER);
        let other = Arc::new(crate::Database::memory().expect("db"));
        save_db_entries(&other, KEPT_MCP, KEPT_PROVIDER);
        crate::services::webdav_sync::upload(&other, &mut settings.clone())
            .await
            .expect("other device uploads");

        let mut this_device = settings.clone();
        let result = crate::commands::webdav_sync::download_and_resync(&state, &mut this_device)
            .await
            .expect("first download");
        assert!(result.get("warning").is_none(), "{result}");
        assert!(result.get("liveCleanup").is_none(), "{result}");
        assert_eq!(live_claude_mcp_ids(), vec![KEPT_MCP, OWN_MCP]);
        assert_eq!(
            live_opencode_provider_ids(),
            vec![KEPT_PROVIDER, OWN_PROVIDER]
        );

        // The own entries come back into the database (startup import), and
        // the other device replaces KEPT with NEXT.
        save_db_entries(&state.db, OWN_MCP, OWN_PROVIDER);
        let other = Arc::new(crate::Database::memory().expect("db"));
        save_db_entries(&other, NEXT_MCP, NEXT_PROVIDER);
        crate::services::webdav_sync::upload(&other, &mut settings.clone())
            .await
            .expect("other device uploads again");

        let result = crate::commands::webdav_sync::download_and_resync(&state, &mut this_device)
            .await
            .expect("second download");
        server.abort();
        assert!(result.get("warning").is_none(), "{result}");
        assert_eq!(result["liveCleanup"]["mcpServers"], json!([KEPT_MCP]));
        assert_eq!(
            result["liveCleanup"]["providers"],
            json!({ "opencode": [KEPT_PROVIDER] })
        );
        assert_eq!(live_claude_mcp_ids(), vec![NEXT_MCP, OWN_MCP]);
        assert_eq!(
            live_opencode_provider_ids(),
            vec![NEXT_PROVIDER, OWN_PROVIDER]
        );
    }

    /// CCS-205 follow-up: a snapshot without MCP servers or OpenCode providers
    /// comes from a device that deleted its last one, so a download removes
    /// the synced ones here too, and still keeps what this device never synced.
    #[tokio::test]
    #[serial_test::serial]
    async fn download_applies_deleting_the_last_entry_of_a_category_elsewhere() {
        const OWN_MCP: &str = "own-mcp";
        const OWN_PROVIDER: &str = "own-oc";

        let home = TestHome::new();
        let _no_proxy = loopback::ensure_no_proxy_for_loopback();
        let store = Arc::new(Mutex::new(fake_object_store::State::default()));
        let (base_url, server) =
            fake_object_store::spawn(fake_object_store::Conditional::Supported, store).await;
        let mut settings = webdav_settings(base_url);
        let state = new_state(&home);

        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        crate::services::webdav_sync::upload(&state.db, &mut settings)
            .await
            .expect("upload");
        add_entries(&state, OWN_MCP, OWN_PROVIDER);
        // Another device deletes its last MCP server and OpenCode provider. It
        // keeps a Claude provider: an import needs a provider or an MCP server.
        let other = Arc::new(crate::Database::memory().expect("db"));
        let claude = Provider::with_id(
            "claude-1".to_string(),
            "Claude".to_string(),
            json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "k" } }),
            None,
        );
        other
            .save_provider("claude", &claude)
            .expect("save provider");
        crate::services::webdav_sync::upload(&other, &mut settings.clone())
            .await
            .expect("other device uploads");

        let result = crate::commands::webdav_sync::download_and_resync(&state, &mut settings)
            .await
            .expect("download");
        server.abort();
        assert!(result.get("warning").is_none(), "{result}");
        assert_eq!(
            result["liveCleanup"]["mcpServers"],
            json!([DROPPED_MCP]),
            "{result}"
        );
        assert_eq!(
            result["liveCleanup"]["providers"],
            json!({ "opencode": [DROPPED_PROVIDER] }),
            "{result}"
        );
        assert_backup_holds(&result, "claude", DROPPED_MCP);
        assert_backup_holds(&result, "opencode", DROPPED_PROVIDER);
        assert_eq!(live_claude_mcp_ids(), vec![OWN_MCP]);
        assert_eq!(live_opencode_provider_ids(), vec![OWN_PROVIDER]);
    }

    /// CCS-205 follow-up: a snapshot exported by a client that predates an
    /// additive app (here schema v9, before Hermes) has no rows for the app
    /// whatever its user did, so a download keeps that app's synced providers.
    /// What that client does know (MCP servers, OpenCode) is still applied.
    #[tokio::test]
    #[serial_test::serial]
    async fn download_keeps_providers_of_an_app_the_uploading_client_predates() {
        const SYNCED_HERMES: &str = "synced-hermes";

        let home = TestHome::new();
        let _no_proxy = loopback::ensure_no_proxy_for_loopback();
        let store = Arc::new(Mutex::new(fake_object_store::State::default()));
        let (base_url, server) =
            fake_object_store::spawn(fake_object_store::Conditional::Supported, store).await;
        let mut settings = webdav_settings(base_url);
        let state = new_state(&home);
        std::fs::create_dir_all(home.path().join(".hermes")).expect("hermes dir");

        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        ProviderService::add(
            &state,
            AppType::Hermes,
            hermes_provider(SYNCED_HERMES),
            true,
        )
        .expect("add Hermes provider");
        assert_eq!(live_hermes_provider_ids(), vec![SYNCED_HERMES]);
        crate::services::webdav_sync::upload(&state.db, &mut settings)
            .await
            .expect("upload");
        // The other device runs a client from before Hermes (schema v9) and
        // has deleted its MCP server and OpenCode provider.
        let other = Arc::new(crate::Database::memory().expect("db"));
        let claude = Provider::with_id(
            "claude-1".to_string(),
            "Claude".to_string(),
            json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "k" } }),
            None,
        );
        other
            .save_provider("claude", &claude)
            .expect("save provider");
        crate::Database::set_user_version(&other.conn.lock().unwrap(), 9)
            .expect("set user_version");
        crate::services::webdav_sync::upload(&other, &mut settings.clone())
            .await
            .expect("other device uploads");

        let result = crate::commands::webdav_sync::download_and_resync(&state, &mut settings)
            .await
            .expect("download");
        server.abort();
        assert!(result.get("warning").is_none(), "{result}");
        assert_eq!(
            result["liveCleanup"]["mcpServers"],
            json!([DROPPED_MCP]),
            "{result}"
        );
        assert_eq!(
            result["liveCleanup"]["providers"],
            json!({ "opencode": [DROPPED_PROVIDER] }),
            "{result}"
        );
        assert_eq!(live_hermes_provider_ids(), vec![SYNCED_HERMES]);
        assert!(live_claude_mcp_ids().is_empty());
        assert!(live_opencode_provider_ids().is_empty());
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn webdav_download_removes_entries_dropped_since_the_last_upload() {
        let home = TestHome::new();
        let _no_proxy = loopback::ensure_no_proxy_for_loopback();
        let store = Arc::new(Mutex::new(fake_object_store::State::default()));
        let (base_url, server) =
            fake_object_store::spawn(fake_object_store::Conditional::Supported, store).await;
        let mut settings = webdav_settings(base_url);
        let state = new_state(&home);

        add_entries(&state, KEPT_MCP, KEPT_PROVIDER);
        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        crate::services::webdav_sync::upload(&state.db, &mut settings)
            .await
            .expect("upload");
        // Another device deletes DROPPED and uploads.
        let other = Arc::new(crate::Database::memory().expect("db"));
        save_db_entries(&other, KEPT_MCP, KEPT_PROVIDER);
        crate::services::webdav_sync::upload(&other, &mut settings.clone())
            .await
            .expect("other device uploads");

        let result = crate::commands::webdav_sync::download_and_resync(&state, &mut settings)
            .await
            .expect("download");
        server.abort();
        assert_eq!(result["status"], "downloaded");
        assert_only_kept_entries_live(&result);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn s3_download_removes_entries_dropped_since_the_last_upload() {
        let home = TestHome::new();
        let _no_proxy = loopback::ensure_no_proxy_for_loopback();
        let store = Arc::new(Mutex::new(fake_object_store::State::default()));
        let (endpoint, server) =
            fake_object_store::spawn(fake_object_store::Conditional::Supported, store.clone())
                .await;
        let mut settings = crate::settings::S3SyncSettings {
            enabled: true,
            endpoint,
            bucket: "bucket".to_string(),
            region: "us-east-1".to_string(),
            access_key_id: "AK".to_string(),
            secret_access_key: "SK".to_string(),
            allow_insecure_http: Some(true),
            ..Default::default()
        };
        settings.normalize();
        let state = new_state(&home);

        add_entries(&state, KEPT_MCP, KEPT_PROVIDER);
        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        crate::services::s3_sync::upload(&state.db, &mut settings)
            .await
            .expect("upload");
        assert!(
            store
                .lock()
                .unwrap()
                .files
                .keys()
                .any(|path| path.starts_with("/bucket/") && path.ends_with("manifest.json")),
            "path-style S3 upload"
        );
        // Another device deletes DROPPED and uploads.
        let other = Arc::new(crate::Database::memory().expect("db"));
        save_db_entries(&other, KEPT_MCP, KEPT_PROVIDER);
        crate::services::s3_sync::upload(&other, &mut settings.clone())
            .await
            .expect("other device uploads");

        let result = crate::commands::s3_sync::download_and_resync(&state, &mut settings)
            .await
            .expect("download");
        server.abort();
        assert_eq!(result["status"], "downloaded");
        assert_only_kept_entries_live(&result);
    }
}

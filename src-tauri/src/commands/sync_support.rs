use indexmap::IndexMap;
use serde_json::{json, Value};

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::services::provider::ProviderService;
use crate::services::McpService;
use crate::settings;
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

/// Shared tail of every restore path (backup restore, SQL import, WebDAV and
/// S3 download): project the new database into the live configs, then remove
/// the MCP servers and additive-app providers that `before` had and the
/// database no longer has. Best-effort: every failure, including one to read
/// the state before the restore, ends up in the returned error, which callers
/// report as a warning because the restore itself already succeeded.
pub(crate) fn run_post_restore_sync(
    state: &AppState,
    before: PreRestoreState,
) -> Result<(), AppError> {
    let mut failures: Vec<String> = Vec::new();
    if let Err(err) = run_post_import_sync(state) {
        failures.push(err.to_string());
    }

    let mcp = before.mcp_servers.and_then(|mcp_before| {
        let mcp_after = McpService::get_all_servers(state).map_err(|e| e.to_string())?;
        Ok((mcp_before, mcp_after))
    });
    match mcp {
        Ok((mcp_before, mcp_after)) => {
            for (id, server) in &mcp_before {
                if mcp_after.contains_key(id) {
                    continue;
                }
                if let Err(err) = McpService::remove_server_from_live(state, server) {
                    failures.push(format!("MCP {id}: {err}"));
                }
            }
        }
        Err(err) => failures.push(format!("MCP: {err}")),
    }

    match before.additive_providers {
        Ok(ids) => failures
            .extend(ProviderService::remove_dropped_additive_providers_from_live(state, &ids)),
        Err(err) => failures.push(err),
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(AppError::Message(failures.join("; ")))
    }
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

/// CCS-205: every restore path (SQL import, WebDAV and S3 download; the .db
/// restore is covered in tests/import_export_sync.rs) removes the MCP servers
/// and additive-app providers that the restored data no longer has.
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

    fn new_state(home: &TestHome) -> AppState {
        crate::settings::reload_settings().expect("reload settings");
        std::fs::create_dir_all(home.path().join(".claude")).expect("claude dir");
        std::fs::create_dir_all(home.path().join(".config").join("opencode"))
            .expect("opencode dir");
        AppState::new(std::sync::Arc::new(crate::Database::memory().expect("db")))
    }

    /// An MCP server enabled for Claude and an OpenCode provider, both live.
    fn add_entries(state: &AppState, mcp_id: &str, provider_id: &str) {
        McpService::upsert_server(
            state,
            McpServer::imported(
                mcp_id,
                json!({ "type": "stdio", "command": "echo" }),
                &AppType::Claude,
            ),
        )
        .expect("add MCP server");
        let provider = Provider::with_id(
            provider_id.to_string(),
            format!("Provider {provider_id}"),
            json!({
                "npm": "@ai-sdk/openai-compatible",
                "name": format!("Provider {provider_id}"),
                "options": { "baseURL": "https://api.example.com/v1", "apiKey": "k" },
                "models": { "gpt-4o": { "name": "GPT-4o" } }
            }),
            None,
        );
        ProviderService::add(state, AppType::OpenCode, provider, true)
            .expect("add OpenCode provider");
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

    fn assert_both_entries_live() {
        assert_eq!(live_claude_mcp_ids(), vec![DROPPED_MCP, KEPT_MCP]);
        assert_eq!(
            live_opencode_provider_ids(),
            vec![DROPPED_PROVIDER, KEPT_PROVIDER]
        );
    }

    fn assert_only_kept_entries_live(result: &Value) {
        assert!(
            result.get("warning").is_none(),
            "unexpected warning: {result}"
        );
        assert_eq!(live_claude_mcp_ids(), vec![KEPT_MCP]);
        assert_eq!(live_opencode_provider_ids(), vec![KEPT_PROVIDER]);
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

    #[tokio::test]
    #[serial_test::serial]
    async fn webdav_download_removes_entries_the_snapshot_dropped() {
        let home = TestHome::new();
        let _no_proxy = loopback::ensure_no_proxy_for_loopback();
        let store = Arc::new(Mutex::new(fake_object_store::State::default()));
        let (base_url, server) =
            fake_object_store::spawn(fake_object_store::Conditional::Supported, store).await;
        let mut settings = crate::settings::WebDavSyncSettings {
            enabled: true,
            base_url,
            username: "u".to_string(),
            password: "p".to_string(),
            ..Default::default()
        };
        settings.normalize();
        let state = new_state(&home);

        add_entries(&state, KEPT_MCP, KEPT_PROVIDER);
        crate::services::webdav_sync::upload(&state.db, &mut settings)
            .await
            .expect("upload");
        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        assert_both_entries_live();

        let result = crate::commands::webdav_sync::download_and_resync(&state, &mut settings)
            .await
            .expect("download");
        server.abort();
        assert_eq!(result["status"], "downloaded");
        assert_only_kept_entries_live(&result);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn s3_download_removes_entries_the_snapshot_dropped() {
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
        add_entries(&state, DROPPED_MCP, DROPPED_PROVIDER);
        assert_both_entries_live();

        let result = crate::commands::s3_sync::download_and_resync(&state, &mut settings)
            .await
            .expect("download");
        server.abort();
        assert_eq!(result["status"], "downloaded");
        assert_only_kept_entries_live(&result);
    }
}

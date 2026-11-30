use super::provider::{sanitize_claude_settings_for_live, ProviderService};
use crate::app_config::{AppType, MultiAppConfig};
use crate::error::AppError;
use crate::provider::Provider;
use chrono::Utc;
use serde_json::Value;
use std::fs;
use std::path::Path;

const MAX_BACKUPS: usize = 10;

/// 配置导入导出相关业务逻辑
pub struct ConfigService;

impl ConfigService {
    /// 为当前 config.json 创建备份，返回备份 ID（若文件不存在则返回空字符串）。
    pub fn create_backup(config_path: &Path) -> Result<String, AppError> {
        if !config_path.exists() {
            return Ok(String::new());
        }

        let timestamp = Utc::now().format("%Y%m%d_%H%M%S");
        let backup_id = format!("backup_{timestamp}");

        let backup_dir = config_path
            .parent()
            .ok_or_else(|| AppError::Config("Invalid config path".into()))?
            .join("backups");

        fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;

        let backup_path = backup_dir.join(format!("{backup_id}.json"));
        let contents = fs::read(config_path).map_err(|e| AppError::io(config_path, e))?;
        crate::config::atomic_write(&backup_path, &contents)?;

        Self::cleanup_old_backups(&backup_dir, MAX_BACKUPS)?;

        Ok(backup_id)
    }

    fn cleanup_old_backups(backup_dir: &Path, retain: usize) -> Result<(), AppError> {
        if retain == 0 {
            return Ok(());
        }

        let entries = match fs::read_dir(backup_dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .map(|ext| ext == "json")
                        .unwrap_or(false)
                })
                .collect::<Vec<_>>(),
            Err(_) => return Ok(()),
        };

        if entries.len() <= retain {
            return Ok(());
        }

        let remove_count = entries.len().saturating_sub(retain);
        let mut sorted = entries;

        sorted.sort_by(|a, b| {
            let a_time = a.metadata().and_then(|m| m.modified()).ok();
            let b_time = b.metadata().and_then(|m| m.modified()).ok();
            a_time.cmp(&b_time)
        });

        for entry in sorted.into_iter().take(remove_count) {
            if let Err(err) = fs::remove_file(entry.path()) {
                log::warn!(
                    "Failed to remove old backup {}: {}",
                    entry.path().display(),
                    err
                );
            }
        }

        Ok(())
    }

    /// 同步当前供应商到对应的 live 配置。
    pub fn sync_current_providers_to_live(config: &mut MultiAppConfig) -> Result<(), AppError> {
        Self::sync_current_provider_for_app(config, &AppType::Claude)?;
        Self::sync_current_provider_for_app(config, &AppType::Codex)?;
        Self::sync_current_provider_for_app(config, &AppType::Gemini)?;
        Self::sync_current_provider_for_app(config, &AppType::GrokBuild)?;
        Ok(())
    }

    fn sync_current_provider_for_app(
        config: &mut MultiAppConfig,
        app_type: &AppType,
    ) -> Result<(), AppError> {
        let (current_id, provider) = {
            let manager = match config.get_manager(app_type) {
                Some(manager) => manager,
                None => return Ok(()),
            };

            if manager.current.is_empty() {
                return Ok(());
            }

            let current_id = manager.current.clone();
            let provider = match manager.providers.get(&current_id) {
                Some(provider) => provider.clone(),
                None => {
                    log::warn!(
                        "当前应用 {app_type:?} 的供应商 {current_id} 不存在，跳过 live 同步"
                    );
                    return Ok(());
                }
            };
            (current_id, provider)
        };

        crate::services::app_registry::get(app_type)
            .live()
            .sync_legacy_current(config, &current_id, &provider)?;

        Ok(())
    }

    pub(crate) fn sync_codex_live(
        config: &mut MultiAppConfig,
        provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        let settings = provider.settings_config.as_object().ok_or_else(|| {
            AppError::Config(crate::tr!("provider.codexConfigNotObject", provider_id))
        })?;
        let auth = settings.get("auth").ok_or_else(|| {
            AppError::Config(crate::tr!("provider.codexConfigMissingAuth", provider_id))
        })?;
        if !auth.is_object() {
            return Err(AppError::Config(crate::tr!(
                "provider.codexAuthNotObject",
                provider_id
            )));
        }
        let cfg_text = settings.get("config").and_then(Value::as_str);

        let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);

        crate::codex_config::write_codex_provider_live_with_catalog(
            &provider.settings_config,
            provider.category.as_deref(),
            auth,
            cfg_text,
            profile,
        )?;
        // 注意：MCP 同步在 v3.7.0 中已通过 McpService 进行，不再在此调用
        // sync_enabled_to_codex 使用旧的 config.mcp.codex 结构，在新架构中为空
        // MCP 的启用/禁用应通过 McpService::toggle_app 进行

        let cfg_text_after = crate::codex_config::read_and_validate_codex_config_text()?;
        if let Some(manager) = config.get_manager_mut(&AppType::Codex) {
            if let Some(target) = manager.providers.get_mut(provider_id) {
                if let Some(obj) = target.settings_config.as_object_mut() {
                    let mut restored = serde_json::json!({
                        "auth": auth.clone(),
                        "config": cfg_text_after,
                    });
                    let restore_provider_token =
                        crate::codex_config::should_restore_codex_provider_token_for_backfill(
                            provider.category.as_deref(),
                            &provider.settings_config,
                        );
                    crate::codex_config::restore_codex_settings_for_backfill(
                        &mut restored,
                        &provider.settings_config,
                        restore_provider_token,
                    )?;
                    // 必须同时写回 auth 和 config: backfill 会把 live 的
                    // experimental_bearer_token 移到 restored.auth.OPENAI_API_KEY。
                    if let Some(restored_obj) = restored.as_object() {
                        if let Some(auth_value) = restored_obj.get("auth") {
                            obj.insert("auth".to_string(), auth_value.clone());
                        }
                        if let Some(config_value) = restored_obj.get("config") {
                            obj.insert("config".to_string(), config_value.clone());
                        }
                    }
                }
            }
        }

        Ok(())
    }

    pub(crate) fn sync_claude_live(
        config: &mut MultiAppConfig,
        provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        use crate::config::{read_json_file, write_json_file};

        let settings_path = crate::config::get_claude_settings_path();
        if let Some(parent) = settings_path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        let settings = sanitize_claude_settings_for_live(&provider.settings_config);
        write_json_file(&settings_path, &settings)?;

        let live_after = read_json_file::<serde_json::Value>(&settings_path)?;
        if let Some(manager) = config.get_manager_mut(&AppType::Claude) {
            if let Some(target) = manager.providers.get_mut(provider_id) {
                target.settings_config = live_after;
            }
        }

        Ok(())
    }

    pub(crate) fn sync_gemini_live(
        config: &mut MultiAppConfig,
        provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        use crate::gemini_config::{env_to_json, read_gemini_env};

        ProviderService::write_gemini_live(provider)?;

        // 读回实际写入的内容并更新到配置中（包含 settings.json）
        let live_after_env = read_gemini_env()?;
        let settings_path = crate::gemini_config::get_gemini_settings_path();
        let live_after_config = if settings_path.exists() {
            crate::config::read_json_file(&settings_path)?
        } else {
            serde_json::json!({})
        };
        let mut live_after = env_to_json(&live_after_env);
        if let Some(obj) = live_after.as_object_mut() {
            obj.insert("config".to_string(), live_after_config);
        }

        if let Some(manager) = config.get_manager_mut(&AppType::Gemini) {
            if let Some(target) = manager.providers.get_mut(provider_id) {
                target.settings_config = live_after;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points HOME / USERPROFILE / CC_SWITCH_TEST_HOME at a temp dir.
    struct TestHome {
        _dir: tempfile::TempDir,
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut saved = Vec::new();
            for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
                saved.push((key, std::env::var_os(key)));
                std::env::set_var(key, dir.path());
            }
            Self { _dir: dir, saved }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    #[test]
    fn backup_of_missing_file_is_empty_id() {
        let dir = tempfile::tempdir().unwrap();
        let id = ConfigService::create_backup(&dir.path().join("config.json")).unwrap();
        assert!(id.is_empty());
        assert!(!dir.path().join("backups").exists());
    }

    #[test]
    fn backup_copies_content_and_keeps_ten() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.json");
        std::fs::write(&config, r#"{"v":1}"#).unwrap();
        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        // 12 older backups plus one non-JSON file that must be ignored.
        for i in 0..12 {
            std::fs::write(backups.join(format!("backup_old_{i:02}.json")), "{}").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::fs::write(backups.join("notes.txt"), "keep me").unwrap();

        let id = ConfigService::create_backup(&config).unwrap();
        assert!(id.starts_with("backup_"));
        assert_eq!(
            std::fs::read_to_string(backups.join(format!("{id}.json"))).unwrap(),
            r#"{"v":1}"#
        );
        let json_count = std::fs::read_dir(&backups)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "json")
            })
            .count();
        assert_eq!(json_count, MAX_BACKUPS);
        assert!(backups.join("notes.txt").exists());
        assert!(
            !backups.join("backup_old_00.json").exists(),
            "oldest pruned"
        );
    }

    #[test]
    fn cleanup_with_zero_retain_or_missing_dir_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        ConfigService::cleanup_old_backups(&dir.path().join("missing"), 3).unwrap();
        std::fs::write(dir.path().join("a.json"), "{}").unwrap();
        ConfigService::cleanup_old_backups(dir.path(), 0).unwrap();
        assert!(dir.path().join("a.json").exists());
    }

    #[test]
    fn codex_live_sync_rejects_malformed_settings() {
        let mut config = MultiAppConfig::default();
        for (settings, needle) in [
            (serde_json::json!("str"), "必须是对象"),
            (serde_json::json!({"config": ""}), "缺少 auth"),
            (serde_json::json!({"auth": "x"}), "JSON 对象"),
        ] {
            let provider = Provider::with_id("c".into(), "C".into(), settings, None);
            let err = ConfigService::sync_codex_live(&mut config, "c", &provider).unwrap_err();
            assert!(err.to_string().contains(needle), "{err}");
        }
    }

    #[test]
    #[serial_test::serial]
    fn sync_current_claude_provider_writes_live_and_backfills() {
        let _home = TestHome::new();
        let mut config = MultiAppConfig::default();
        let provider = Provider::with_id(
            "p1".into(),
            "P1".into(),
            serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://api.example.com"}}),
            None,
        );
        {
            let manager = config.get_manager_mut(&AppType::Claude).unwrap();
            manager.providers.insert("p1".into(), provider);
            manager.current = "p1".into();
        }
        ConfigService::sync_current_providers_to_live(&mut config).unwrap();
        let live: Value =
            crate::config::read_json_file(&crate::config::get_claude_settings_path()).unwrap();
        assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://api.example.com");
        let stored = &config.get_manager(&AppType::Claude).unwrap().providers["p1"];
        assert_eq!(stored.settings_config, live);
    }

    #[test]
    fn sync_skips_apps_without_a_valid_current_provider() {
        let mut config = MultiAppConfig::default();
        // current points at a provider that does not exist: skipped, no error
        config.get_manager_mut(&AppType::Codex).unwrap().current = "ghost".into();
        ConfigService::sync_current_providers_to_live(&mut config).unwrap();
    }
}

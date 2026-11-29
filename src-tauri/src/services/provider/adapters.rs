//! Per-app live-config adapters (CCS-204).
//!
//! Every client app cc-switch manages implements [`AppAdapter`]; generic code
//! dispatches through [`adapter_for`] instead of repeating `match app_type`.
//! All live writes go through [`write_live_with_backup`], which keeps the last
//! [`LIVE_BACKUP_RETAIN`] copies of each live file before overwriting it.

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::app_config::AppType;
use crate::codex_config::{get_codex_auth_path, get_codex_config_path};
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::error::AppError;
use crate::provider::Provider;

use super::live::{
    remove_hermes_provider_from_live, remove_openclaw_provider_from_live,
    remove_opencode_provider_from_live, sanitize_claude_settings_for_live, write_gemini_live,
};

/// How an app's live config holds providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveMode {
    /// One active provider owns the live file (Claude, Codex, Gemini, …).
    Exclusive,
    /// All providers coexist in one file (OpenCode, OpenClaw, Hermes).
    Additive,
}

pub trait AppAdapter: Send + Sync {
    fn app(&self) -> AppType;
    fn mode(&self) -> LiveMode;
    /// Live files this adapter writes (backed up before every write).
    fn live_paths(&self) -> Vec<PathBuf>;
    /// Reads the current live config in the provider `settings_config` shape.
    fn read_live(&self) -> Result<Value, AppError>;
    /// Writes a provider to the live config.
    fn write_live(&self, provider: &Provider) -> Result<(), AppError>;
    /// Removes a provider from the live config (additive apps only).
    fn remove_from_live(&self, _provider_id: &str) -> Result<(), AppError> {
        Ok(())
    }
    /// Whether a provider is present in the live config (additive apps only).
    fn provider_exists_in_live(&self, _provider_id: &str) -> Result<bool, AppError> {
        Ok(false)
    }
}

pub struct ClaudeAdapter;

impl AppAdapter for ClaudeAdapter {
    fn app(&self) -> AppType {
        AppType::Claude
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Exclusive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![get_claude_settings_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        let path = get_claude_settings_path();
        if !path.exists() {
            return Err(AppError::localized(
                "claude.live.missing",
                "Claude Code 配置文件不存在",
                "Claude settings file is missing",
            ));
        }
        read_json_file(&path)
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        let path = get_claude_settings_path();
        let settings = sanitize_claude_settings_for_live(&provider.settings_config);
        write_json_file(&path, &settings)?;
        Ok(())
    }
}

pub struct ClaudeDesktopAdapter;

impl AppAdapter for ClaudeDesktopAdapter {
    fn app(&self) -> AppType {
        AppType::ClaudeDesktop
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Exclusive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn read_live(&self) -> Result<Value, AppError> {
        Err(AppError::localized(
            "claude_desktop.live.read_unsupported",
            "Claude Desktop 3P 配置不支持作为通用 live 配置导入，请使用“从 Claude 导入兼容供应商”。",
            "Claude Desktop 3P configuration cannot be imported as a generic live config. Use 'Import compatible providers from Claude' instead.",
        ))
    }

    fn write_live(&self, _provider: &Provider) -> Result<(), AppError> {
        Err(AppError::localized(
            "claude_desktop.live.requires_db_context",
            "Claude Desktop 配置写入需要通过供应商切换流程执行",
            "Claude Desktop configuration must be written through the provider switch flow",
        ))
    }
}

pub struct CodexAdapter;

impl AppAdapter for CodexAdapter {
    fn app(&self) -> AppType {
        AppType::Codex
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Exclusive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![get_codex_auth_path(), get_codex_config_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        let mut result = crate::codex_config::read_codex_live_settings()?;
        // `modelCatalog` is a cc-switch private field that lives only in
        // the DB SSOT plus the `cc-switch-model-catalog.json` projection
        // file — it is never inlined into `auth.json` or `config.toml`.
        // Reverse-parse the projection so the edit form for the active
        // Codex provider doesn't see an empty mapping table.
        if let Ok(Some(model_catalog)) =
            crate::codex_config::read_codex_model_catalog_simplified_from_live()
        {
            if let Some(obj) = result.as_object_mut() {
                obj.insert("modelCatalog".to_string(), model_catalog);
            }
        }
        Ok(result)
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        let obj = provider
            .settings_config
            .as_object()
            .ok_or_else(|| AppError::Config("Codex 供应商配置必须是 JSON 对象".to_string()))?;
        let auth = obj
            .get("auth")
            .ok_or_else(|| AppError::Config("Codex 供应商配置缺少 'auth' 字段".to_string()))?;
        let config_str = obj.get("config").and_then(|v| v.as_str());

        // Native (direct) Responses and Anthropic providers must suppress Codex's
        // freeform apply_patch custom tool via the generated catalog; chat/proxy
        // providers keep the default tool set. Uses the same Anthropic detection as
        // the proxy router (apiFormat meta/settings + TOML wire_api).
        let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);

        crate::codex_config::write_codex_provider_live_with_catalog(
            &provider.settings_config,
            provider.category.as_deref(),
            auth,
            config_str,
            profile,
        )?;
        Ok(())
    }
}

pub struct GeminiAdapter;

impl AppAdapter for GeminiAdapter {
    fn app(&self) -> AppType {
        AppType::Gemini
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Exclusive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![
            crate::gemini_config::get_gemini_env_path(),
            crate::gemini_config::get_gemini_settings_path(),
        ]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        use crate::gemini_config::{
            env_to_json, get_gemini_env_path, get_gemini_settings_path, read_gemini_env,
        };

        // Read .env file (environment variables)
        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err(AppError::localized(
                "gemini.env.missing",
                "Gemini .env 文件不存在",
                "Gemini .env file not found",
            ));
        }

        let env_map = read_gemini_env()?;
        let env_json = env_to_json(&env_map);
        let env_obj = env_json.get("env").cloned().unwrap_or_else(|| json!({}));

        // Read settings.json file (MCP config etc.)
        let settings_path = get_gemini_settings_path();
        let config_obj = if settings_path.exists() {
            read_json_file(&settings_path)?
        } else {
            json!({})
        };

        // Return complete structure: { "env": {...}, "config": {...} }
        Ok(json!({
            "env": env_obj,
            "config": config_obj
        }))
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        // Delegate to write_gemini_live which handles env file writing correctly
        write_gemini_live(provider)?;
        Ok(())
    }
}

pub struct GrokBuildAdapter;

impl AppAdapter for GrokBuildAdapter {
    fn app(&self) -> AppType {
        AppType::GrokBuild
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Exclusive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![crate::grok_config::get_grok_config_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        crate::grok_config::read_grok_live_settings()
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        crate::grok_config::write_grok_provider_live(provider)?;
        Ok(())
    }
}

pub struct OpenCodeAdapter;

impl AppAdapter for OpenCodeAdapter {
    fn app(&self) -> AppType {
        AppType::OpenCode
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Additive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![crate::opencode_config::get_opencode_config_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        use crate::opencode_config::{get_opencode_config_path, read_opencode_config};

        let config_path = get_opencode_config_path();
        if !config_path.exists() {
            return Err(AppError::localized(
                "opencode.config.missing",
                "OpenCode 配置文件不存在",
                "OpenCode configuration file not found",
            ));
        }

        let config = read_opencode_config()?;
        Ok(config)
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        // OpenCode uses additive mode - write provider to config
        use crate::opencode_config;
        use crate::provider::OpenCodeProviderConfig;

        // Defensive check: if settings_config is a full config structure, extract provider fragment
        let config_to_write = if let Some(obj) = provider.settings_config.as_object() {
            // Detect full config structure (has $schema or top-level provider field)
            if obj.contains_key("$schema") || obj.contains_key("provider") {
                log::warn!(
                    "OpenCode provider '{}' has full config structure in settings_config, attempting to extract fragment",
                    provider.id
                );
                // Try to extract from provider.{id}
                obj.get("provider")
                    .and_then(|p| p.get(&provider.id))
                    .cloned()
                    .unwrap_or_else(|| provider.settings_config.clone())
            } else {
                provider.settings_config.clone()
            }
        } else {
            provider.settings_config.clone()
        };

        // Convert settings_config to OpenCodeProviderConfig
        let opencode_config_result =
            serde_json::from_value::<OpenCodeProviderConfig>(config_to_write.clone());

        match opencode_config_result {
            Ok(config) => {
                opencode_config::set_typed_provider(&provider.id, &config)?;
                log::info!("OpenCode provider '{}' written to live config", provider.id);
            }
            Err(e) => {
                log::warn!(
                    "Failed to parse OpenCode provider config for '{}': {}",
                    provider.id,
                    e
                );
                // Only write if config looks like a valid provider fragment
                if config_to_write.get("npm").is_some() || config_to_write.get("options").is_some()
                {
                    opencode_config::set_provider(&provider.id, config_to_write)?;
                    log::info!(
                        "OpenCode provider '{}' written as raw JSON to live config",
                        provider.id
                    );
                } else {
                    return Err(AppError::Message(format!(
                        "OpenCode provider '{}' has invalid config structure for live config (must contain 'npm' or 'options')",
                        provider.id
                    )));
                }
            }
        }
        Ok(())
    }

    fn provider_exists_in_live(&self, provider_id: &str) -> Result<bool, AppError> {
        crate::opencode_config::get_providers().map(|providers| providers.contains_key(provider_id))
    }

    fn remove_from_live(&self, provider_id: &str) -> Result<(), AppError> {
        remove_opencode_provider_from_live(provider_id)
    }
}

pub struct OpenClawAdapter;

impl AppAdapter for OpenClawAdapter {
    fn app(&self) -> AppType {
        AppType::OpenClaw
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Additive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![crate::openclaw_config::get_openclaw_config_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        use crate::openclaw_config::{get_openclaw_config_path, read_openclaw_config};

        let config_path = get_openclaw_config_path();
        if !config_path.exists() {
            return Err(AppError::localized(
                "openclaw.config.missing",
                "OpenClaw 配置文件不存在",
                "OpenClaw configuration file not found",
            ));
        }

        let config = read_openclaw_config()?;
        Ok(config)
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        // OpenClaw uses additive mode - write provider to config
        use crate::openclaw_config;
        use crate::openclaw_config::OpenClawProviderConfig;

        // Convert settings_config to OpenClawProviderConfig
        let openclaw_config_result =
            serde_json::from_value::<OpenClawProviderConfig>(provider.settings_config.clone());

        match openclaw_config_result {
            Ok(config) => {
                openclaw_config::set_typed_provider(&provider.id, &config)?;
                log::info!("OpenClaw provider '{}' written to live config", provider.id);
            }
            Err(e) => {
                log::warn!(
                    "Failed to parse OpenClaw provider config for '{}': {}",
                    provider.id,
                    e
                );
                // Try to write as raw JSON if it looks valid
                if provider.settings_config.get("baseUrl").is_some()
                    || provider.settings_config.get("api").is_some()
                    || provider.settings_config.get("models").is_some()
                {
                    openclaw_config::set_provider(&provider.id, provider.settings_config.clone())?;
                    log::info!(
                        "OpenClaw provider '{}' written as raw JSON to live config",
                        provider.id
                    );
                } else {
                    return Err(AppError::Message(format!(
                        "OpenClaw provider '{}' has invalid config structure for live config (must contain 'baseUrl', 'api', or 'models')",
                        provider.id
                    )));
                }
            }
        }
        Ok(())
    }

    fn provider_exists_in_live(&self, provider_id: &str) -> Result<bool, AppError> {
        crate::openclaw_config::get_providers().map(|providers| providers.contains_key(provider_id))
    }

    fn remove_from_live(&self, provider_id: &str) -> Result<(), AppError> {
        remove_openclaw_provider_from_live(provider_id)
    }
}

pub struct HermesAdapter;

impl AppAdapter for HermesAdapter {
    fn app(&self) -> AppType {
        AppType::Hermes
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Additive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![crate::hermes_config::get_hermes_config_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        let config_path = crate::hermes_config::get_hermes_config_path();
        if !config_path.exists() {
            return Err(AppError::localized(
                "hermes.config.missing",
                "Hermes 配置文件不存在",
                "Hermes configuration file not found",
            ));
        }
        let yaml_config = crate::hermes_config::read_hermes_config()?;
        let config = crate::hermes_config::yaml_to_json(&yaml_config)?;
        Ok(config)
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        crate::hermes_config::set_provider(&provider.id, provider.settings_config.clone())?;
        log::debug!("Hermes provider '{}' written to live config", provider.id);
        Ok(())
    }

    fn provider_exists_in_live(&self, provider_id: &str) -> Result<bool, AppError> {
        crate::hermes_config::get_providers().map(|providers| providers.contains_key(provider_id))
    }

    fn remove_from_live(&self, provider_id: &str) -> Result<(), AppError> {
        remove_hermes_provider_from_live(provider_id)
    }
}

/// The adapter for an app.
pub fn adapter_for(app: &AppType) -> &'static dyn AppAdapter {
    match app {
        AppType::Claude => &ClaudeAdapter,
        AppType::ClaudeDesktop => &ClaudeDesktopAdapter,
        AppType::Codex => &CodexAdapter,
        AppType::Gemini => &GeminiAdapter,
        AppType::GrokBuild => &GrokBuildAdapter,
        AppType::OpenCode => &OpenCodeAdapter,
        AppType::OpenClaw => &OpenClawAdapter,
        AppType::Hermes => &HermesAdapter,
    }
}

/// Number of rotating pre-write backups kept per live file.
pub const LIVE_BACKUP_RETAIN: usize = 5;

fn live_backup_dir(app: &AppType) -> PathBuf {
    crate::config::get_app_config_dir()
        .join("live-backups")
        .join(app.as_str())
}

/// Copies each existing live file into `~/.cc-switch/live-backups/<app>/`
/// (keeping the newest [`LIVE_BACKUP_RETAIN`]) before it gets overwritten.
/// Backup problems are logged, never fatal.
pub fn backup_live_files(adapter: &dyn AppAdapter) {
    let dir = live_backup_dir(&adapter.app());
    for path in adapter.live_paths() {
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log::warn!("创建 live 备份目录失败: {e}");
            return;
        }
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S%3f");
        let target = dir.join(format!("{name}.{stamp}.bak"));
        match std::fs::read(&path) {
            Ok(bytes) => {
                if let Err(e) = crate::config::atomic_write_with_mode(&target, &bytes, 0o600) {
                    log::warn!("备份 {} 失败: {e}", path.display());
                    continue;
                }
            }
            Err(e) => {
                log::warn!("读取 {} 以备份失败: {e}", path.display());
                continue;
            }
        }
        prune_backups(&dir, name);
    }
}

fn prune_backups(dir: &std::path::Path, name: &str) {
    let prefix = format!("{name}.");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".bak"))
        })
        .collect();
    backups.sort();
    while backups.len() > LIVE_BACKUP_RETAIN {
        let oldest = backups.remove(0);
        let _ = std::fs::remove_file(oldest);
    }
}

/// Writes a provider to an app's live config after backing up the files.
pub fn write_live_with_backup(app: &AppType, provider: &Provider) -> Result<(), AppError> {
    let adapter = adapter_for(app);
    backup_live_files(adapter);
    adapter.write_live(provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_has_an_adapter_with_matching_identity() {
        for app in AppType::all() {
            let adapter = adapter_for(&app);
            assert_eq!(adapter.app(), app);
            assert_eq!(
                adapter.mode() == LiveMode::Additive,
                app.is_additive_mode(),
                "{app:?}"
            );
        }
    }

    #[test]
    fn backups_rotate_and_keep_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..(LIVE_BACKUP_RETAIN + 3) {
            std::fs::write(
                dir.path().join(format!("settings.json.2026010{i}.bak")),
                b"x",
            )
            .unwrap();
        }
        prune_backups(dir.path(), "settings.json");
        let mut left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left.len(), LIVE_BACKUP_RETAIN);
        assert!(left[0].contains("20260103"), "oldest removed: {left:?}");
    }
}

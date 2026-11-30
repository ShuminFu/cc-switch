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

    // ---- capabilities (CCS-608): `None` = the app does not have it ----

    /// Directory holding the app's config files (shown / opened in the UI).
    fn config_dir(&self) -> Result<PathBuf, AppError>;
    /// How unified MCP servers are projected into the app's live config.
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        None
    }
    /// Base directory and file name of the app's prompt file.
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        None
    }
    /// Default skills directory (before any user override).
    fn skills_dir(&self) -> Option<PathBuf> {
        None
    }
    /// User-configured config-dir override, when the app supports one.
    fn override_dir(&self) -> Option<PathBuf> {
        None
    }
    /// Extracts the shareable common-config snippet from provider settings.
    fn common_config(&self) -> Option<CommonConfigExtractor> {
        None
    }
    /// Provider-owned vs user-owned key classification of the live file
    /// (CCS-410).
    fn owned_keys(&self) -> Option<&'static dyn super::ownership::KeyOwnership> {
        None
    }
    /// Key paths a provider writes into the app's live settings, compared
    /// against organisation-managed settings (CCS-719). `None` when the app
    /// has no known managed-settings location.
    fn managed_settings_keys(&self) -> Option<ManagedKeysExtractor> {
        None
    }
}

/// Lists the live-settings key paths a provider's settings write.
pub type ManagedKeysExtractor = fn(&Value) -> Vec<String>;

/// Extracts the shareable common-config snippet from a provider's settings.
pub type CommonConfigExtractor = fn(&Value) -> Result<String, AppError>;

fn home() -> PathBuf {
    crate::config::get_home_dir()
}

/// Parent of a live file, or `~/<fallback>` when it has none.
fn dir_of(primary: PathBuf, fallback_dir: &str) -> Result<PathBuf, AppError> {
    primary
        .parent()
        .map(|p| p.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(fallback_dir)))
        .ok_or_else(|| {
            AppError::localized(
                "home_dir_not_found",
                format!("无法确定 {fallback_dir} 配置目录：用户主目录不存在"),
                format!("Cannot determine {fallback_dir} config directory: user home not found"),
            )
        })
}

pub struct ClaudeAdapter;

impl AppAdapter for ClaudeAdapter {
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::config::get_claude_config_dir())
    }
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        Some(crate::mcp::CLAUDE)
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(dir_of(get_claude_settings_path(), ".claude").map(|d| (d, "CLAUDE.md")))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".claude").join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_claude_override_dir()
    }
    fn common_config(&self) -> Option<CommonConfigExtractor> {
        Some(super::ProviderService::extract_claude_common_config)
    }
    fn owned_keys(&self) -> Option<&'static dyn super::ownership::KeyOwnership> {
        Some(&super::ownership::ClaudeKeys)
    }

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
    fn managed_settings_keys(&self) -> Option<ManagedKeysExtractor> {
        Some(crate::managed_settings::claude_provider_keys)
    }
}

pub struct ClaudeDesktopAdapter;

impl AppAdapter for ClaudeDesktopAdapter {
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        crate::claude_desktop_config::get_config_library_path()
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".claude-desktop").join("skills"))
    }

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
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::codex_config::get_codex_config_dir())
    }
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        Some(crate::mcp::CODEX)
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(dir_of(get_codex_auth_path(), ".codex").map(|d| (d, "AGENTS.md")))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".codex").join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_codex_override_dir()
    }
    fn common_config(&self) -> Option<CommonConfigExtractor> {
        Some(super::ProviderService::extract_codex_common_config)
    }
    fn owned_keys(&self) -> Option<&'static dyn super::ownership::KeyOwnership> {
        Some(&super::ownership::CodexKeys)
    }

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
    fn managed_settings_keys(&self) -> Option<ManagedKeysExtractor> {
        Some(crate::managed_settings::codex_provider_keys)
    }
}

pub struct GeminiAdapter;

impl AppAdapter for GeminiAdapter {
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::gemini_config::get_gemini_dir())
    }
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        Some(crate::mcp::GEMINI)
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(Ok((crate::gemini_config::get_gemini_dir(), "GEMINI.md")))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".gemini").join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_gemini_override_dir()
    }
    fn common_config(&self) -> Option<CommonConfigExtractor> {
        Some(super::ProviderService::extract_gemini_common_config)
    }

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
    fn managed_settings_keys(&self) -> Option<ManagedKeysExtractor> {
        Some(crate::managed_settings::gemini_provider_keys)
    }
}

pub struct GrokBuildAdapter;

impl AppAdapter for GrokBuildAdapter {
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::grok_config::get_grok_config_dir())
    }
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        Some(crate::mcp::GROKBUILD)
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(Ok((crate::grok_config::get_grok_config_dir(), "AGENTS.md")))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".grok").join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_grok_override_dir()
    }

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
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::opencode_config::get_opencode_dir())
    }
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        Some(crate::mcp::OPENCODE)
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(Ok((
            crate::opencode_config::get_opencode_dir(),
            "AGENTS.md",
        )))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".config").join("opencode").join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_opencode_override_dir()
    }
    fn common_config(&self) -> Option<CommonConfigExtractor> {
        Some(super::ProviderService::extract_opencode_common_config)
    }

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
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::openclaw_config::get_openclaw_dir())
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(Ok((
            crate::openclaw_config::get_openclaw_dir(),
            "AGENTS.md",
        )))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(home().join(".openclaw").join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_openclaw_override_dir()
    }
    fn common_config(&self) -> Option<CommonConfigExtractor> {
        Some(super::ProviderService::extract_openclaw_common_config)
    }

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
    fn config_dir(&self) -> Result<PathBuf, AppError> {
        Ok(crate::hermes_config::get_hermes_dir())
    }
    fn mcp(&self) -> Option<crate::mcp::McpProjection> {
        Some(crate::mcp::HERMES)
    }
    fn prompts(&self) -> Option<Result<(PathBuf, &'static str), AppError>> {
        Some(Ok((crate::hermes_config::get_hermes_dir(), "AGENTS.md")))
    }
    fn skills_dir(&self) -> Option<PathBuf> {
        Some(crate::hermes_config::get_hermes_dir().join("skills"))
    }
    fn override_dir(&self) -> Option<PathBuf> {
        crate::settings::get_hermes_override_dir()
    }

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

/// Copies each existing live file into the app's live namespace of the
/// [`BackupStore`](crate::backup_store::BackupStore)
/// (`~/.cc-switch/live-backups/<app>/<file>.<stamp>.bak`, pruned to the one
/// backup retention setting, CCS-610) before it gets overwritten. Backup
/// problems are logged, never fatal.
pub fn backup_live_files(adapter: &dyn AppAdapter) {
    let store = crate::backup_store::BackupStore::live(adapter.app().as_str());
    for path in adapter.live_paths() {
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                if let Err(e) = store.save(&format!("{name}."), "bak", &bytes) {
                    log::warn!("备份 {} 失败: {e}", path.display());
                }
            }
            Err(e) => {
                log::warn!("读取 {} 以备份失败: {e}", path.display());
            }
        }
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

    /// Golden table of the per-app capabilities (CCS-608). Changing a row
    /// changes what the app supports: update deliberately.
    #[test]
    #[serial_test::serial]
    fn golden_capabilities_per_app() {
        let home = tempfile::tempdir().unwrap();
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        // (app, mcp, prompt file name, skills dir suffix, common config, owned keys)
        type Row = (
            AppType,
            bool,
            Option<&'static str>,
            &'static str,
            bool,
            bool,
        );
        let table: &[Row] = &[
            (
                AppType::Claude,
                true,
                Some("CLAUDE.md"),
                ".claude/skills",
                true,
                true,
            ),
            (
                AppType::ClaudeDesktop,
                false,
                None,
                ".claude-desktop/skills",
                false,
                false,
            ),
            (
                AppType::Codex,
                true,
                Some("AGENTS.md"),
                ".codex/skills",
                true,
                true,
            ),
            (
                AppType::Gemini,
                true,
                Some("GEMINI.md"),
                ".gemini/skills",
                true,
                false,
            ),
            (
                AppType::GrokBuild,
                true,
                Some("AGENTS.md"),
                ".grok/skills",
                false,
                false,
            ),
            (
                AppType::OpenCode,
                true,
                Some("AGENTS.md"),
                ".config/opencode/skills",
                true,
                false,
            ),
            (
                AppType::OpenClaw,
                false,
                Some("AGENTS.md"),
                ".openclaw/skills",
                true,
                false,
            ),
            (
                AppType::Hermes,
                true,
                Some("AGENTS.md"),
                "skills",
                false,
                false,
            ),
        ];
        assert_eq!(table.len(), AppType::all().count(), "every app has a row");
        for (app, mcp, prompt, skills, common, owned) in table {
            let adapter = adapter_for(app);
            assert_eq!(adapter.mcp().is_some(), *mcp, "{app:?} mcp");
            let prompt_name = adapter
                .prompts()
                .map(|r| r.unwrap().1)
                .map(|name| name.to_string());
            assert_eq!(prompt_name.as_deref(), *prompt, "{app:?} prompts");
            let skills_dir = adapter.skills_dir().expect("skills dir");
            assert!(
                skills_dir.ends_with(skills),
                "{app:?} skills dir {}",
                skills_dir.display()
            );
            assert_eq!(
                adapter.common_config().is_some(),
                *common,
                "{app:?} common config"
            );
            assert_eq!(adapter.owned_keys().is_some(), *owned, "{app:?} owned keys");
            assert!(adapter.config_dir().is_ok() || *app == AppType::ClaudeDesktop);
        }

        match old_home {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn app_type_deserializes_like_from_str() {
        for (raw, expected) in [
            ("\"claude\"", AppType::Claude),
            ("\"claude-desktop\"", AppType::ClaudeDesktop),
            ("\"claude_desktop\"", AppType::ClaudeDesktop),
            ("\"claudeDesktop\"", AppType::ClaudeDesktop),
            ("\" Codex \"", AppType::Codex),
            ("\"grok\"", AppType::GrokBuild),
            ("\"grokbuild\"", AppType::GrokBuild),
            ("\"hermes\"", AppType::Hermes),
        ] {
            let parsed: AppType = serde_json::from_str(raw).unwrap();
            assert_eq!(parsed, expected, "{raw}");
        }
        let err = serde_json::from_str::<AppType>("\"nope\"").unwrap_err();
        assert!(err.to_string().contains("unsupported_app"), "{err}");
        // Serialization is unchanged.
        assert_eq!(
            serde_json::to_string(&AppType::ClaudeDesktop).unwrap(),
            "\"claude-desktop\""
        );
        assert_eq!(
            serde_json::to_string(&AppType::GrokBuild).unwrap(),
            "\"grokbuild\""
        );
    }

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
        const RETAIN: usize = 5;
        let dir = tempfile::tempdir().unwrap();
        for i in 0..(RETAIN + 3) {
            let path = dir.path().join(format!("settings.json.2026010{i}.bak"));
            std::fs::write(&path, b"x").unwrap();
            // Distinct, increasing modification times (the store orders by them).
            let mtime = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000 + i as u64);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(mtime)
                .unwrap();
        }
        crate::backup_store::BackupStore::at("live/claude", dir.path()).prune_series(
            "settings.json.",
            "bak",
            RETAIN,
        );
        let mut left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left.len(), RETAIN);
        assert!(left[0].contains("20260103"), "oldest removed: {left:?}");
    }
}

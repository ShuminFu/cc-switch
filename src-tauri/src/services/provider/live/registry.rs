//! Per-app provider/live-config behaviour behind one registry (REF-01).
//!
//! Every [`AppType`] has exactly one [`AppLive`] implementation. Code that
//! used to `match app_type` to validate provider settings, write / read the
//! live config, import the default provider or apply the shared common-config
//! snippet now looks the app up with [`app_live`] instead. Each impl keeps the
//! logic (and the error / skip semantics) of the match arm it replaced.

use super::*;
use crate::app_config::MultiAppConfig;
use crate::services::config::ConfigService;
use crate::services::provider::ProviderService;

pub(crate) trait AppLive: Sync {
    fn app(&self) -> AppType;
    /// App-specific shape checks for a provider's `settings_config`.
    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError>;
    /// Write a provider's settings as the app's live config.
    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError>;
    /// Read the app's current live settings.
    fn read_settings(&self) -> Result<Value, AppError>;
    /// Read the live settings to seed the default provider on first import.
    /// Additive-mode apps never get here (`import_default_config` returns early).
    fn read_import_settings(&self) -> Result<Value, AppError>;
    /// Extract the common-config snippet from a settings value (empty when the
    /// app has no common config).
    fn extract_common_config(&self, _settings: &Value) -> Result<String, AppError> {
        Ok(String::new())
    }
    /// Does `settings` already contain the (trimmed, non-empty) snippet?
    fn contains_common_config(&self, _settings: &Value, _snippet: &str) -> bool {
        false
    }
    /// Strip the (trimmed, non-empty) snippet from `settings`.
    fn remove_common_config(&self, settings: &Value, _snippet: &str) -> Result<Value, AppError> {
        Ok(settings.clone())
    }
    /// Merge the (trimmed, non-empty) snippet into `settings`.
    fn apply_common_config(&self, settings: &Value, _snippet: &str) -> Result<Value, AppError> {
        Ok(settings.clone())
    }
    /// Write the current provider of a legacy `MultiAppConfig` (config
    /// import) to the live config. No-op by default: Claude Desktop 3P
    /// profiles are managed by `claude_desktop_config`, and additive-mode apps
    /// keep their providers directly in the live file.
    fn sync_legacy_current(
        &self,
        _config: &mut MultiAppConfig,
        _provider_id: &str,
        _provider: &Provider,
    ) -> Result<(), AppError> {
        Ok(())
    }
}

struct ClaudeApp;
struct ClaudeDesktopApp;
struct CodexApp;
struct GeminiApp;
struct GrokApp;

impl AppLive for ClaudeApp {
    fn sync_legacy_current(
        &self,
        config: &mut MultiAppConfig,
        provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        ConfigService::sync_claude_live(config, provider_id, provider)
    }

    fn app(&self) -> AppType {
        AppType::Claude
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.claude.settings.not_object",
                "Claude 配置必须是 JSON 对象",
                "Claude configuration must be a JSON object",
            ));
        }
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        let path = get_claude_settings_path();
        let settings = sanitize_claude_settings_for_live(&provider.settings_config);
        write_json_file(&path, &settings)?;
        Ok(())
    }

    fn read_settings(&self) -> Result<Value, AppError> {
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

    fn read_import_settings(&self) -> Result<Value, AppError> {
        let settings_path = get_claude_settings_path();
        if !settings_path.exists() {
            return Err(AppError::localized(
                "claude.live.missing",
                "Claude Code 配置文件不存在",
                "Claude settings file is missing",
            ));
        }
        let mut v = read_json_file::<Value>(&settings_path)?;
        let _ = normalize_claude_models_in_value(&mut v);
        Ok(v)
    }

    fn extract_common_config(&self, settings: &Value) -> Result<String, AppError> {
        ProviderService::extract_claude_common_config(settings)
    }

    fn contains_common_config(&self, settings: &Value, trimmed: &str) -> bool {
        match serde_json::from_str::<Value>(trimmed) {
            Ok(source) if source.is_object() => json_is_subset(settings, &source),
            _ => false,
        }
    }

    fn remove_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let source = serde_json::from_str::<Value>(trimmed)
            .map_err(|e| AppError::Message(format!("Invalid Claude common config: {e}")))?;
        let mut result = settings.clone();
        json_deep_remove(&mut result, &source);
        Ok(result)
    }

    fn apply_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let source = serde_json::from_str::<Value>(trimmed)
            .map_err(|e| AppError::Message(format!("Invalid Claude common config: {e}")))?;
        let mut result = settings.clone();
        json_deep_merge(&mut result, &source);
        Ok(result)
    }
}

impl AppLive for ClaudeDesktopApp {
    fn app(&self) -> AppType {
        AppType::ClaudeDesktop
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        crate::claude_desktop_config::validate_provider(provider)?;
        Ok(())
    }

    fn write_snapshot(&self, _provider: &Provider) -> Result<(), AppError> {
        Err(AppError::localized(
            "claude_desktop.live.requires_db_context",
            "Claude Desktop 配置写入需要通过供应商切换流程执行",
            "Claude Desktop configuration must be written through the provider switch flow",
        ))
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        Err(AppError::localized(
            "claude_desktop.live.read_unsupported",
            "Claude Desktop 3P 配置不支持作为通用 live 配置导入，请使用“从 Claude 导入兼容供应商”。",
            "Claude Desktop 3P configuration cannot be imported as a generic live config. Use 'Import compatible providers from Claude' instead.",
        ))
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        Err(AppError::localized(
            "claude_desktop.import_unsupported",
            "Claude Desktop 3P 配置不能通过通用导入读取，请使用“从 Claude 导入兼容供应商”。",
            "Claude Desktop 3P config cannot be imported through the generic import flow. Use 'Import compatible providers from Claude' instead.",
        ))
    }
}

impl AppLive for CodexApp {
    fn sync_legacy_current(
        &self,
        config: &mut MultiAppConfig,
        provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        ConfigService::sync_codex_live(config, provider_id, provider)
    }

    fn app(&self) -> AppType {
        AppType::Codex
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        let settings = provider.settings_config.as_object().ok_or_else(|| {
            AppError::localized(
                "provider.codex.settings.not_object",
                "Codex 配置必须是 JSON 对象",
                "Codex configuration must be a JSON object",
            )
        })?;

        let auth = settings.get("auth").ok_or_else(|| {
            AppError::localized(
                "provider.codex.auth.missing",
                format!("供应商 {} 缺少 auth 配置", provider.id),
                format!("Provider {} is missing auth configuration", provider.id),
            )
        })?;
        if !auth.is_object() {
            return Err(AppError::localized(
                "provider.codex.auth.not_object",
                format!("供应商 {} 的 auth 配置必须是 JSON 对象", provider.id),
                format!(
                    "Provider {} auth configuration must be a JSON object",
                    provider.id
                ),
            ));
        }

        if let Some(config_value) = settings.get("config") {
            if !(config_value.is_string() || config_value.is_null()) {
                return Err(AppError::localized(
                    "provider.codex.config.invalid_type",
                    "Codex config 字段必须是字符串",
                    "Codex config field must be a string",
                ));
            }
            if let Some(cfg_text) = config_value.as_str() {
                crate::codex_config::validate_config_toml(cfg_text)?;
            }
        }
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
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

    fn read_settings(&self) -> Result<Value, AppError> {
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

    fn read_import_settings(&self) -> Result<Value, AppError> {
        crate::codex_config::read_codex_live_settings()
    }

    fn extract_common_config(&self, settings: &Value) -> Result<String, AppError> {
        ProviderService::extract_codex_common_config(settings)
    }

    fn contains_common_config(&self, settings: &Value, trimmed: &str) -> bool {
        let config_toml = settings.get("config").and_then(Value::as_str).unwrap_or("");
        if config_toml.trim().is_empty() {
            return false;
        }

        let target_doc = match config_toml.parse::<DocumentMut>() {
            Ok(doc) => doc,
            Err(_) => return false,
        };
        let source_doc = match trimmed.parse::<DocumentMut>() {
            Ok(doc) => doc,
            Err(_) => return false,
        };

        toml_item_is_subset(target_doc.as_item(), source_doc.as_item())
    }

    fn remove_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let mut result = settings.clone();
        let config_toml = settings.get("config").and_then(Value::as_str).unwrap_or("");
        let mut target_doc = if config_toml.trim().is_empty() {
            DocumentMut::new()
        } else {
            config_toml.parse::<DocumentMut>().map_err(|e| {
                AppError::Message(format!(
                    "Invalid Codex config.toml while removing common config: {e}"
                ))
            })?
        };
        let source_doc = trimmed
            .parse::<DocumentMut>()
            .map_err(|e| AppError::Message(format!("Invalid Codex common config snippet: {e}")))?;

        remove_toml_table_like(target_doc.as_table_mut(), source_doc.as_table());
        if let Some(obj) = result.as_object_mut() {
            obj.insert("config".to_string(), Value::String(target_doc.to_string()));
        }
        Ok(result)
    }

    fn apply_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let mut result = settings.clone();
        let config_toml = settings.get("config").and_then(Value::as_str).unwrap_or("");
        let mut target_doc = if config_toml.trim().is_empty() {
            DocumentMut::new()
        } else {
            config_toml.parse::<DocumentMut>().map_err(|e| {
                AppError::Message(format!(
                    "Invalid Codex config.toml while applying common config: {e}"
                ))
            })?
        };
        let source_doc = trimmed
            .parse::<DocumentMut>()
            .map_err(|e| AppError::Message(format!("Invalid Codex common config snippet: {e}")))?;

        merge_toml_table_like(target_doc.as_table_mut(), source_doc.as_table());
        if let Some(obj) = result.as_object_mut() {
            obj.insert("config".to_string(), Value::String(target_doc.to_string()));
        }
        Ok(result)
    }
}

impl AppLive for GeminiApp {
    fn sync_legacy_current(
        &self,
        config: &mut MultiAppConfig,
        provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        ConfigService::sync_gemini_live(config, provider_id, provider)
    }

    fn app(&self) -> AppType {
        AppType::Gemini
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        use crate::gemini_config::validate_gemini_settings;
        validate_gemini_settings(&provider.settings_config)?;
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        // Delegate to write_gemini_live which handles env file writing correctly
        write_gemini_live(provider)?;
        Ok(())
    }

    fn read_settings(&self) -> Result<Value, AppError> {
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

    fn read_import_settings(&self) -> Result<Value, AppError> {
        use crate::gemini_config::{
            env_to_json, get_gemini_env_path, get_gemini_settings_path, read_gemini_env,
        };

        // Read .env file (environment variables)
        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err(AppError::localized(
                "gemini.live.missing",
                "Gemini 配置文件不存在",
                "Gemini configuration file is missing",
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

    fn extract_common_config(&self, settings: &Value) -> Result<String, AppError> {
        ProviderService::extract_gemini_common_config(settings)
    }

    fn contains_common_config(&self, settings: &Value, trimmed: &str) -> bool {
        match serde_json::from_str::<Value>(trimmed) {
            Ok(Value::Object(source_map)) => {
                let Some(target_map) = settings.get("env").and_then(Value::as_object) else {
                    return false;
                };
                source_map.iter().all(|(key, source_value)| {
                    target_map
                        .get(key)
                        .is_some_and(|target_value| json_is_subset(target_value, source_value))
                })
            }
            _ => false,
        }
    }

    fn remove_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let source = serde_json::from_str::<Value>(trimmed)
            .map_err(|e| AppError::Message(format!("Invalid Gemini common config: {e}")))?;
        let mut result = settings.clone();
        if let Some(env) = result.get_mut("env") {
            json_deep_remove(env, &source);
        }
        Ok(result)
    }

    fn apply_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let source = serde_json::from_str::<Value>(trimmed)
            .map_err(|e| AppError::Message(format!("Invalid Gemini common config: {e}")))?;
        let mut result = settings.clone();
        if let Some(env) = result.get_mut("env") {
            json_deep_merge(env, &source);
        } else if let Some(obj) = result.as_object_mut() {
            obj.insert("env".to_string(), source);
        }
        Ok(result)
    }
}

impl AppLive for GrokApp {
    fn sync_legacy_current(
        &self,
        _config: &mut MultiAppConfig,
        _provider_id: &str,
        provider: &Provider,
    ) -> Result<(), AppError> {
        crate::grok_config::write_grok_provider_live(provider)
    }

    fn app(&self) -> AppType {
        AppType::GrokBuild
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        let settings = provider.settings_config.as_object().ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.settings.not_object",
                "Grok Build 配置必须是 JSON 对象",
                "Grok Build configuration must be a JSON object",
            )
        })?;
        let config = settings
            .get("config")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AppError::localized(
                    "provider.grokbuild.config.missing",
                    "Grok Build 配置缺少 config 字段",
                    "Grok Build configuration is missing the config field",
                )
            })?;
        crate::grok_config::validate_config_toml(config)?;
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        crate::grok_config::write_grok_provider_live(provider)?;
        Ok(())
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        crate::grok_config::read_grok_live_settings()
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        let mut settings = crate::grok_config::read_grok_live_settings()?;
        crate::grok_config::strip_grok_mcp_servers_from_settings(&mut settings)?;
        Ok(settings)
    }
}

impl AppLive for OpenCodeLive {
    fn app(&self) -> AppType {
        AppType::OpenCode
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        // OpenCode uses a different config structure: { npm, options, models }
        // Basic validation - must be an object
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.opencode.settings.not_object",
                "OpenCode 配置必须是 JSON 对象",
                "OpenCode configuration must be a JSON object",
            ));
        }
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        self.write_provider(provider)
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        AdditiveLive::read_live_settings(self)
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        unreachable!("additive mode apps are handled by early return")
    }

    fn extract_common_config(&self, settings: &Value) -> Result<String, AppError> {
        ProviderService::extract_opencode_common_config(settings)
    }
}

impl AppLive for OpenClawLive {
    fn app(&self) -> AppType {
        AppType::OpenClaw
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        // OpenClaw uses config structure: { baseUrl, apiKey, api, models }
        // Basic validation - must be an object
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.openclaw.settings.not_object",
                "OpenClaw 配置必须是 JSON 对象",
                "OpenClaw configuration must be a JSON object",
            ));
        }
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        self.write_provider(provider)
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        AdditiveLive::read_live_settings(self)
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        unreachable!("additive mode apps are handled by early return")
    }

    fn extract_common_config(&self, settings: &Value) -> Result<String, AppError> {
        ProviderService::extract_openclaw_common_config(settings)
    }
}

impl AppLive for HermesLive {
    fn app(&self) -> AppType {
        AppType::Hermes
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        // Hermes: accept any JSON object for now
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.hermes.settings.not_object",
                "Hermes 配置必须是 JSON 对象",
                "Hermes configuration must be a JSON object",
            ));
        }
        Ok(())
    }

    fn write_snapshot(&self, provider: &Provider) -> Result<(), AppError> {
        self.write_provider(provider)
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        AdditiveLive::read_live_settings(self)
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        unreachable!("additive mode apps are handled by early return")
    }
}

/// Every app, in `AppType::all()` order.
static APPS: [&dyn AppLive; 8] = [
    &ClaudeApp,
    &ClaudeDesktopApp,
    &CodexApp,
    &GeminiApp,
    &GrokApp,
    &OpenCodeLive,
    &OpenClawLive,
    &HermesLive,
];

/// Registry lookup. Total over `AppType` (checked by a unit test).
pub(crate) fn app_live(app: &AppType) -> &'static dyn AppLive {
    APPS.iter()
        .copied()
        .find(|a| &a.app() == app)
        .expect("every AppType has an AppLive implementation")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_every_app_exactly_once() {
        for app in AppType::all() {
            assert_eq!(app_live(&app).app(), app);
            assert_eq!(APPS.iter().filter(|a| a.app() == app).count(), 1);
        }
        assert_eq!(APPS.len(), AppType::all().count());
    }
}

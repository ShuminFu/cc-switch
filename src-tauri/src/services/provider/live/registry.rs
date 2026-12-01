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
    /// The app this implements (checked against the registry in tests).
    // Justified: implemented by every app but only read by the registry consistency tests.
    #[cfg_attr(not(test), allow(dead_code))]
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

    // ── Per-app hooks of the provider service (REF-01). Defaults are the
    // generic behaviour; an app overrides only what it does differently. ──

    /// Normalize a provider's settings before validation and storage.
    fn normalize_settings(&self, _provider: &mut Provider) {}

    /// The exclusive OMO-style variant `category` activates instead of the
    /// live config (OpenCode's Oh-My-OpenCode providers).
    fn omo_variant(
        &self,
        _category: Option<&str>,
    ) -> Option<&'static crate::services::omo::OmoVariant> {
        None
    }

    /// Switching to `provider` always takes the normal (non-proxy) path.
    fn switches_directly(&self, provider: &Provider) -> bool {
        self.omo_variant(provider.category.as_deref()).is_some()
    }

    /// Live writes go straight to the live config even while a takeover
    /// backup exists (the proxy never owns this app's live config).
    fn bypasses_takeover_backup(&self) -> bool {
        false
    }

    /// Final adjustments of the effective settings (provider + common config).
    fn finish_effective_settings(&self, _settings: &mut Value, _provider: &Provider) {}

    /// Write the effective provider to the live config.
    fn write_effective(&self, _db: &Database, provider: &Provider) -> Result<(), AppError> {
        self.write_snapshot(provider)
    }

    /// Undo what CC Switch injected into the live settings before they are
    /// backfilled into `provider`.
    fn restore_for_backfill(&self, _provider: &Provider, live_settings: Value) -> Value {
        live_settings
    }

    /// Category of the provider seeded from the live config on first import.
    fn import_category(&self, _settings: &Value) -> &'static str {
        "custom"
    }

    /// Runs after a normal switch wrote the live config.
    fn after_switch(&self, _provider: &Provider, _warnings: &mut Vec<String>) {}
}

pub(crate) struct ClaudeApp;
pub(crate) struct ClaudeDesktopApp;
pub(crate) struct CodexApp;
pub(crate) struct GeminiApp;
pub(crate) struct GrokApp;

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

    fn normalize_settings(&self, provider: &mut Provider) {
        let mut v = provider.settings_config.clone();
        if normalize_claude_models_in_value(&mut v) {
            provider.settings_config = v;
        }
    }

    fn finish_effective_settings(&self, settings: &mut Value, provider: &Provider) {
        super::finish_claude_effective_settings(settings, provider);
    }

    fn restore_for_backfill(&self, provider: &Provider, live_settings: Value) -> Value {
        super::restore_claude_live_for_backfill(provider, live_settings)
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.claude.settings.not_object",
                crate::tr!("provider.claudeSettingsNotObject"),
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
                crate::tr!("claude.liveMissing"),
            ));
        }
        read_json_file(&path)
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        let settings_path = get_claude_settings_path();
        if !settings_path.exists() {
            return Err(AppError::localized(
                "claude.live.missing",
                crate::tr!("claude.liveMissing"),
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
        let source = serde_json::from_str::<Value>(trimmed).map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::InvalidConfig,
                "provider.claudeCommonConfigInvalid",
                e
            ))
        })?;
        let mut result = settings.clone();
        json_deep_remove(&mut result, &source);
        Ok(result)
    }

    fn apply_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let source = serde_json::from_str::<Value>(trimmed).map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::InvalidConfig,
                "provider.claudeCommonConfigInvalid",
                e
            ))
        })?;
        let mut result = settings.clone();
        json_deep_merge(&mut result, &source);
        Ok(result)
    }
}

impl AppLive for ClaudeDesktopApp {
    fn app(&self) -> AppType {
        AppType::ClaudeDesktop
    }

    /// The 3P profile is written directly; the proxy never hot-switches it.
    fn switches_directly(&self, _provider: &Provider) -> bool {
        true
    }

    fn bypasses_takeover_backup(&self) -> bool {
        true
    }

    fn write_effective(&self, db: &Database, provider: &Provider) -> Result<(), AppError> {
        crate::claude_desktop_config::apply_provider(db, provider)?;
        log::info!(
            "Claude Desktop 3P profile '{}' written for provider '{}'",
            crate::claude_desktop_config::PROFILE_ID,
            provider.id
        );
        Ok(())
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        crate::claude_desktop_config::validate_provider(provider)?;
        Ok(())
    }

    fn write_snapshot(&self, _provider: &Provider) -> Result<(), AppError> {
        Err(AppError::localized(
            "claude_desktop.live.requires_db_context",
            crate::tr!("claudeDesktop.liveRequiresSwitch"),
        ))
    }

    fn read_settings(&self) -> Result<Value, AppError> {
        Err(AppError::localized(
            "claude_desktop.live.read_unsupported",
            crate::tr!("claudeDesktop.liveReadUnsupported"),
        ))
    }

    fn read_import_settings(&self) -> Result<Value, AppError> {
        Err(AppError::localized(
            "claude_desktop.import_unsupported",
            crate::tr!("claudeDesktop.importUnsupported"),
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

    fn restore_for_backfill(&self, provider: &Provider, live_settings: Value) -> Value {
        super::restore_codex_live_for_backfill(provider, live_settings)
    }

    /// A live config with ChatGPT login material but no provider key is the
    /// official provider.
    fn import_category(&self, settings: &Value) -> &'static str {
        let config_text = settings.get("config").and_then(Value::as_str);
        let has_provider_key =
            crate::codex_config::extract_codex_api_key(settings.get("auth"), config_text).is_some();
        let has_login_material = settings
            .get("auth")
            .is_some_and(crate::codex_config::codex_auth_has_login_material);

        if has_login_material && !has_provider_key {
            "official"
        } else {
            "custom"
        }
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        let settings = provider.settings_config.as_object().ok_or_else(|| {
            AppError::localized(
                "provider.codex.settings.not_object",
                crate::tr!("provider.codexSettingsMustBeObject"),
            )
        })?;

        let auth = settings.get("auth").ok_or_else(|| {
            AppError::localized(
                "provider.codex.auth.missing",
                crate::tr!("provider.authMissing", id = provider.id),
            )
        })?;
        if !auth.is_object() {
            return Err(AppError::localized(
                "provider.codex.auth.not_object",
                crate::tr!("provider.authNotObject", id = provider.id),
            ));
        }

        if let Some(config_value) = settings.get("config") {
            if !(config_value.is_string() || config_value.is_null()) {
                return Err(AppError::localized(
                    "provider.codex.config.invalid_type",
                    crate::tr!("provider.codexConfigNotString"),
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
            .ok_or_else(|| AppError::Config(crate::tr!("provider.codexSettingsNotObject")))?;
        let auth = obj
            .get("auth")
            .ok_or_else(|| AppError::Config(crate::tr!("provider.codexSettingsMissingAuth")))?;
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
                AppError::from(crate::domain_err!(
                    crate::services::error::ProviderErrorKind::InvalidConfig,
                    "provider.codexConfigTomlInvalid",
                    e
                ))
            })?
        };
        let source_doc = trimmed.parse::<DocumentMut>().map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::InvalidConfig,
                "provider.codexCommonSnippetInvalid",
                e
            ))
        })?;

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
                AppError::from(crate::domain_err!(
                    crate::services::error::ProviderErrorKind::InvalidConfig,
                    "provider.codexConfigTomlInvalid",
                    e
                ))
            })?
        };
        let source_doc = trimmed.parse::<DocumentMut>().map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::InvalidConfig,
                "provider.codexCommonSnippetInvalid",
                e
            ))
        })?;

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
                crate::tr!("gemini.envFileMissing"),
            ));
        }

        let env_map = read_gemini_env()?;
        let env_json = env_to_json(&env_map);
        let env_obj = env_json.get("env").cloned().unwrap_or_else(|| json!({}));

        // Read settings.json file (MCP config etc.)
        let settings_path = get_gemini_settings_path();
        let config_obj = crate::gemini_config::read_gemini_settings_value(&settings_path)?;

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
                crate::tr!("gemini.liveMissing"),
            ));
        }

        let env_map = read_gemini_env()?;
        let env_json = env_to_json(&env_map);
        let env_obj = env_json.get("env").cloned().unwrap_or_else(|| json!({}));

        // Read settings.json file (MCP config etc.)
        let settings_path = get_gemini_settings_path();
        let config_obj = crate::gemini_config::read_gemini_settings_value(&settings_path)?;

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
        let source = serde_json::from_str::<Value>(trimmed).map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::InvalidConfig,
                "provider.geminiCommonConfigInvalid",
                e
            ))
        })?;
        let mut result = settings.clone();
        if let Some(env) = result.get_mut("env") {
            json_deep_remove(env, &source);
        }
        Ok(result)
    }

    fn apply_common_config(&self, settings: &Value, trimmed: &str) -> Result<Value, AppError> {
        let source = serde_json::from_str::<Value>(trimmed).map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::InvalidConfig,
                "provider.geminiCommonConfigInvalid",
                e
            ))
        })?;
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

    fn restore_for_backfill(&self, provider: &Provider, live_settings: Value) -> Value {
        super::restore_grok_live_for_backfill(provider, live_settings)
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        let settings = provider.settings_config.as_object().ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.settings.not_object",
                crate::tr!("grok.settingsNotObject"),
            )
        })?;
        let config = settings
            .get("config")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AppError::localized(
                    "provider.grokbuild.config.missing",
                    crate::tr!("grok.configFieldMissing"),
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

    /// OMO / OMO Slim providers are activated through their own config file.
    fn omo_variant(
        &self,
        category: Option<&str>,
    ) -> Option<&'static crate::services::omo::OmoVariant> {
        match category {
            Some("omo") => Some(&crate::services::omo::STANDARD),
            Some("omo-slim") => Some(&crate::services::omo::SLIM),
            _ => None,
        }
    }

    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        // OpenCode uses a different config structure: { npm, options, models }
        // Basic validation - must be an object
        if !provider.settings_config.is_object() {
            return Err(AppError::localized(
                "provider.opencode.settings.not_object",
                crate::tr!("provider.opencodeSettingsNotObject"),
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
                crate::tr!("provider.openclawSettingsNotObject"),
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

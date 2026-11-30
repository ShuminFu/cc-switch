//! Provider settings validation and credential extraction.
//!
//! The per-app rules are free functions; each `AppAdapter` points at its own
//! (`validate_settings` / `extract_credentials` capabilities, CCS-608).

use super::*;

impl ProviderService {
    pub(super) fn validate_provider_settings(
        app_type: &AppType,
        provider: &Provider,
    ) -> Result<(), AppError> {
        adapters::adapter_for(app_type).validate_settings(provider)?;

        // Validate and clean UsageScript configuration (common for all app types)
        if let Some(meta) = &provider.meta {
            if let Some(multiplier) = meta.cost_multiplier.as_deref() {
                validate_cost_multiplier(multiplier)?;
            }
            if let Some(source) = meta.pricing_model_source.as_deref() {
                validate_pricing_source(source)?;
            }
            if let Some(usage_script) = &meta.usage_script {
                validate_usage_script(usage_script)?;
            }
        }

        Ok(())
    }

    #[allow(dead_code)]
    pub(super) fn extract_credentials(
        provider: &Provider,
        app_type: &AppType,
    ) -> Result<(String, String), AppError> {
        adapters::adapter_for(app_type).extract_credentials(provider)
    }
}

pub(crate) fn validate_claude_settings(provider: &Provider) -> Result<(), AppError> {
    if !provider.settings_config.is_object() {
        return Err(AppError::localized(
            "provider.claude.settings.not_object",
            "Claude 配置必须是 JSON 对象",
            "Claude configuration must be a JSON object",
        ));
    }
    Ok(())
}

pub(crate) fn validate_claude_desktop_settings(provider: &Provider) -> Result<(), AppError> {
    crate::claude_desktop_config::validate_provider(provider)?;
    Ok(())
}

pub(crate) fn validate_codex_settings(provider: &Provider) -> Result<(), AppError> {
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

pub(crate) fn validate_gemini_settings(provider: &Provider) -> Result<(), AppError> {
    use crate::gemini_config::validate_gemini_settings;
    validate_gemini_settings(&provider.settings_config)?;
    Ok(())
}

pub(crate) fn validate_grokbuild_settings(provider: &Provider) -> Result<(), AppError> {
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

pub(crate) fn validate_opencode_settings(provider: &Provider) -> Result<(), AppError> {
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

pub(crate) fn validate_openclaw_settings(provider: &Provider) -> Result<(), AppError> {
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

pub(crate) fn validate_hermes_settings(provider: &Provider) -> Result<(), AppError> {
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

pub(crate) fn extract_claude_credentials(
    provider: &Provider,
) -> Result<(String, String), AppError> {
    let env = provider
        .settings_config
        .get("env")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::localized(
                "provider.claude.env.missing",
                "配置格式错误: 缺少 env",
                "Invalid configuration: missing env section",
            )
        })?;

    let api_key = env
        .get("ANTHROPIC_AUTH_TOKEN")
        .or_else(|| env.get("ANTHROPIC_API_KEY"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            AppError::localized(
                "provider.claude.api_key.missing",
                "缺少 API Key",
                "API key is missing",
            )
        })?
        .to_string();

    let base_url = env
        .get("ANTHROPIC_BASE_URL")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            AppError::localized(
                "provider.claude.base_url.missing",
                "缺少 ANTHROPIC_BASE_URL 配置",
                "Missing ANTHROPIC_BASE_URL configuration",
            )
        })?
        .to_string();

    Ok((api_key, base_url))
}

pub(crate) fn extract_grokbuild_credentials(
    provider: &Provider,
) -> Result<(String, String), AppError> {
    let config_toml = provider
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.config.missing",
                "Grok Build 配置缺少 config 字段",
                "Grok Build configuration is missing the config field",
            )
        })?;
    let (base_url, api_key) =
        crate::grok_config::extract_credentials(config_toml).ok_or_else(|| {
            AppError::localized(
                "provider.grokbuild.credentials.missing",
                "Grok Build 配置缺少 Base URL 或 API Key",
                "Grok Build configuration is missing the base URL or API key",
            )
        })?;
    Ok((api_key, base_url))
}

pub(crate) fn extract_claude_desktop_credentials(
    provider: &Provider,
) -> Result<(String, String), AppError> {
    let credentials = crate::claude_desktop_config::direct_gateway_credentials(provider)?;
    Ok((credentials.api_key, credentials.base_url))
}

pub(crate) fn extract_codex_credentials(provider: &Provider) -> Result<(String, String), AppError> {
    let _auth = provider
        .settings_config
        .get("auth")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::localized(
                "provider.codex.auth.missing",
                "配置格式错误: 缺少 auth",
                "Invalid configuration: missing auth section",
            )
        })?;

    let config_toml = provider
        .settings_config
        .get("config")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let api_key = crate::codex_config::extract_codex_api_key(
        provider.settings_config.get("auth"),
        Some(config_toml),
    )
    .ok_or_else(|| {
        AppError::localized(
            "provider.codex.api_key.missing",
            "缺少 API Key",
            "API key is missing",
        )
    })?;

    let base_url = if config_toml.contains("base_url") {
        let re = Regex::new(r#"base_url\s*=\s*["']([^"']+)["']"#).map_err(|e| {
            AppError::localized(
                "provider.regex_init_failed",
                format!("正则初始化失败: {e}"),
                format!("Failed to initialize regex: {e}"),
            )
        })?;
        re.captures(config_toml)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str().to_string())
            .ok_or_else(|| {
                AppError::localized(
                    "provider.codex.base_url.invalid",
                    "config.toml 中 base_url 格式错误",
                    "base_url in config.toml has invalid format",
                )
            })?
    } else {
        return Err(AppError::localized(
            "provider.codex.base_url.missing",
            "config.toml 中缺少 base_url 配置",
            "base_url is missing from config.toml",
        ));
    };

    Ok((api_key, base_url))
}

pub(crate) fn extract_gemini_credentials(
    provider: &Provider,
) -> Result<(String, String), AppError> {
    use crate::gemini_config::json_to_env;

    let env_map = json_to_env(&provider.settings_config)?;

    let api_key = env_map.get("GEMINI_API_KEY").cloned().ok_or_else(|| {
        AppError::localized(
            "gemini.missing_api_key",
            "缺少 GEMINI_API_KEY",
            "Missing GEMINI_API_KEY",
        )
    })?;

    let base_url = env_map
        .get("GOOGLE_GEMINI_BASE_URL")
        .cloned()
        .unwrap_or_else(|| "https://generativelanguage.googleapis.com".to_string());

    Ok((api_key, base_url))
}

pub(crate) fn extract_opencode_credentials(
    provider: &Provider,
) -> Result<(String, String), AppError> {
    // OpenCode uses options.apiKey and options.baseURL
    let options = provider
        .settings_config
        .get("options")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::localized(
                "provider.opencode.options.missing",
                "配置格式错误: 缺少 options",
                "Invalid configuration: missing options section",
            )
        })?;

    let api_key = options
        .get("apiKey")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            AppError::localized(
                "provider.opencode.api_key.missing",
                "缺少 API Key",
                "API key is missing",
            )
        })?
        .to_string();

    let base_url = options
        .get("baseURL")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok((api_key, base_url))
}

pub(crate) fn extract_openclaw_hermes_credentials(
    provider: &Provider,
) -> Result<(String, String), AppError> {
    // OpenClaw/Hermes use apiKey and baseUrl directly on the object
    let api_key = provider
        .settings_config
        .get("apiKey")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            AppError::localized(
                "provider.openclaw.api_key.missing",
                "缺少 API Key",
                "API key is missing",
            )
        })?
        .to_string();

    let base_url = provider
        .settings_config
        .get("baseUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok((api_key, base_url))
}

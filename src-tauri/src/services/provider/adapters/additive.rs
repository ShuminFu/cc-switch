//! Additive-mode adapters (OpenCode, OpenClaw, Hermes): their live files hold
//! every provider at once, so they also own import from and removal out of
//! the live config (CCS-1202).

use super::*;

pub struct OpenCodeAdapter;

impl AppAdapter for OpenCodeAdapter {
    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        crate::services::provider::validation::validate_opencode_settings(provider)
    }
    fn extract_credentials(&self, provider: &Provider) -> Result<(String, String), AppError> {
        crate::services::provider::validation::extract_opencode_credentials(provider)
    }
    fn usage_credentials(&self, settings: &Value) -> (String, String) {
        // OpenCode (OMO) nests credentials under `options` (the SDK options object).
        let options = settings.get("options");
        (
            str_at(options.and_then(|o| o.get("baseURL"))),
            str_at(options.and_then(|o| o.get("apiKey"))),
        )
    }
    fn deeplink_settings(&self, request: &crate::deeplink::DeepLinkImportRequest) -> Value {
        crate::deeplink::build_opencode_settings(request)
    }
    fn config_status(&self) -> Option<crate::config::ConfigStatus> {
        status_of(
            crate::opencode_config::get_opencode_config_path().exists(),
            crate::opencode_config::get_opencode_dir(),
        )
    }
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
        Some(crate::services::provider::ProviderService::extract_opencode_common_config)
    }

    fn app(&self) -> AppType {
        AppType::OpenCode
    }

    fn mode(&self) -> LiveMode {
        LiveMode::Additive
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        // OMO / OMO Slim switches write their own files (CCS-1016).
        let mut paths = vec![crate::opencode_config::get_opencode_config_path()];
        paths.extend(crate::services::OmoService::tracked_config_paths());
        paths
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

    fn import_from_live(&self, state: &AppState) -> Result<usize, AppError> {
        import_opencode_providers_from_live(state)
    }
}

pub struct OpenClawAdapter;

impl AppAdapter for OpenClawAdapter {
    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        crate::services::provider::validation::validate_openclaw_settings(provider)
    }
    fn extract_credentials(&self, provider: &Provider) -> Result<(String, String), AppError> {
        crate::services::provider::validation::extract_openclaw_hermes_credentials(provider)
    }
    fn usage_credentials(&self, settings: &Value) -> (String, String) {
        // OpenClaw (openclaw.json) flattens credentials at the top level, camelCase.
        (
            str_at(settings.get("baseUrl")),
            str_at(settings.get("apiKey")),
        )
    }
    fn deeplink_settings(&self, request: &crate::deeplink::DeepLinkImportRequest) -> Value {
        crate::deeplink::build_additive_app_settings(request)
    }
    fn config_status(&self) -> Option<crate::config::ConfigStatus> {
        status_of(
            crate::openclaw_config::get_openclaw_config_path().exists(),
            crate::openclaw_config::get_openclaw_dir(),
        )
    }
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
        Some(crate::services::provider::ProviderService::extract_openclaw_common_config)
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

    fn import_from_live(&self, state: &AppState) -> Result<usize, AppError> {
        import_openclaw_providers_from_live(state)
    }
}

pub struct HermesAdapter;

impl AppAdapter for HermesAdapter {
    fn validate_settings(&self, provider: &Provider) -> Result<(), AppError> {
        crate::services::provider::validation::validate_hermes_settings(provider)
    }
    fn extract_credentials(&self, provider: &Provider) -> Result<(String, String), AppError> {
        crate::services::provider::validation::extract_openclaw_hermes_credentials(provider)
    }
    fn usage_credentials(&self, settings: &Value) -> (String, String) {
        // Hermes (config.yaml) flattens credentials at the top level, snake_case.
        (
            str_at(settings.get("base_url")),
            str_at(settings.get("api_key")),
        )
    }
    fn deeplink_settings(&self, request: &crate::deeplink::DeepLinkImportRequest) -> Value {
        crate::deeplink::build_hermes_settings(request)
    }
    fn config_status(&self) -> Option<crate::config::ConfigStatus> {
        status_of(
            crate::hermes_config::get_hermes_config_path().exists(),
            crate::hermes_config::get_hermes_dir(),
        )
    }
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

    fn import_from_live(&self, state: &AppState) -> Result<usize, AppError> {
        import_hermes_providers_from_live(state)
    }
}

/// Remove an OpenCode provider from the live configuration
///
/// This is specific to OpenCode's additive mode - removing a provider
/// from the opencode.json file.
fn remove_opencode_provider_from_live(provider_id: &str) -> Result<(), AppError> {
    use crate::opencode_config;

    // Check if OpenCode config directory exists
    if !opencode_config::get_opencode_dir().exists() {
        log::debug!("OpenCode config directory doesn't exist, skipping removal of '{provider_id}'");
        return Ok(());
    }

    opencode_config::remove_provider(provider_id)?;
    log::info!("OpenCode provider '{provider_id}' removed from live config");

    Ok(())
}

/// Import all providers from OpenCode live config to database
///
/// This imports existing providers from ~/.config/opencode/opencode.json
/// into the CC Switch database. Each provider found will be added to the
/// database with is_current set to false.
fn import_opencode_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    use crate::opencode_config;

    let providers = opencode_config::get_typed_providers()?;
    if providers.is_empty() {
        return Ok(0);
    }

    let mut imported = 0;
    let mut updated = 0;
    let existing_ids = state.db.get_provider_ids("opencode")?;

    for (id, config) in providers {
        // Convert to Value for settings_config
        let settings_config = match serde_json::to_value(&config) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("Failed to serialize OpenCode provider '{id}': {e}");
                continue;
            }
        };

        if existing_ids.contains(&id) {
            match state.db.get_provider_by_id(&id, "opencode") {
                Ok(Some(existing)) => {
                    let display_name = config.name.clone().unwrap_or_else(|| existing.name.clone());
                    if existing.settings_config != settings_config || existing.name != display_name
                    {
                        let mut provider = existing;
                        provider.name = display_name;
                        provider.settings_config = settings_config;
                        if let Err(e) = state.db.save_provider("opencode", &provider) {
                            log::warn!(
                                "Failed to update OpenCode provider '{id}' from live config: {e}"
                            );
                        } else {
                            updated += 1;
                            log::info!("Updated OpenCode provider '{id}' from live config");
                        }
                    }
                }
                Ok(None) => {
                    log::warn!("OpenCode provider '{id}' disappeared while importing live config")
                }
                Err(e) => log::warn!("Failed to look up OpenCode provider '{id}': {e}"),
            }
            continue;
        }

        // Create provider
        let display_name = config.name.clone().unwrap_or_else(|| id.clone());
        let mut provider = Provider::with_id(id.clone(), display_name, settings_config, None);
        provider.meta = Some(crate::provider::ProviderMeta {
            live_config_managed: Some(true),
            ..Default::default()
        });

        // Save to database
        if let Err(e) = state.db.save_provider("opencode", &provider) {
            log::warn!("Failed to import OpenCode provider '{id}': {e}");
            continue;
        }

        imported += 1;
        log::info!("Imported OpenCode provider '{id}' from live config");
    }

    Ok(imported + updated)
}

/// Import all providers from OpenClaw live config to database
///
/// This imports existing providers from ~/.openclaw/openclaw.json
/// into the CC Switch database. Each provider found will be added to the
/// database with is_current set to false.
fn import_openclaw_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    use crate::openclaw_config;

    let providers = openclaw_config::get_typed_providers()?;
    if providers.is_empty() {
        return Ok(0);
    }

    let mut imported = 0;
    let mut updated = 0;
    let existing_ids = state.db.get_provider_ids("openclaw")?;

    for (id, config) in providers {
        // Validate: skip entries with empty id or no models
        if id.trim().is_empty() {
            log::warn!("Skipping OpenClaw provider with empty id");
            continue;
        }
        if config.models.is_empty() {
            log::warn!("Skipping OpenClaw provider '{id}': no models defined");
            continue;
        }

        // Convert to Value for settings_config
        let settings_config = match serde_json::to_value(&config) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("Failed to serialize OpenClaw provider '{id}': {e}");
                continue;
            }
        };

        if existing_ids.contains(&id) {
            match state.db.get_provider_by_id(&id, "openclaw") {
                Ok(Some(existing)) => {
                    if existing.settings_config != settings_config {
                        let mut provider = existing;
                        provider.settings_config = settings_config;
                        if let Err(e) = state.db.save_provider("openclaw", &provider) {
                            log::warn!(
                                "Failed to update OpenClaw provider '{id}' from live config: {e}"
                            );
                        } else {
                            updated += 1;
                            log::info!("Updated OpenClaw provider '{id}' from live config");
                        }
                    }
                }
                Ok(None) => {
                    log::warn!("OpenClaw provider '{id}' disappeared while importing live config")
                }
                Err(e) => log::warn!("Failed to look up OpenClaw provider '{id}': {e}"),
            }
            continue;
        }

        // Determine display name: use first model name if available, otherwise use id
        let display_name = config
            .models
            .first()
            .and_then(|m| m.name.clone())
            .unwrap_or_else(|| id.clone());

        // Create provider
        let mut provider = Provider::with_id(id.clone(), display_name, settings_config, None);
        provider.meta = Some(crate::provider::ProviderMeta {
            live_config_managed: Some(true),
            ..Default::default()
        });

        // Save to database
        if let Err(e) = state.db.save_provider("openclaw", &provider) {
            log::warn!("Failed to import OpenClaw provider '{id}': {e}");
            continue;
        }

        imported += 1;
        log::info!("Imported OpenClaw provider '{id}' from live config");
    }

    Ok(imported + updated)
}

/// Import all providers from Hermes live config to database
///
/// This imports existing providers from ~/.hermes/config.yaml
/// into the CC Switch database. Each provider found will be added to the
/// database with is_current set to false.
fn import_hermes_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    use crate::hermes_config;

    let providers = hermes_config::get_providers()?;
    if providers.is_empty() {
        return Ok(0);
    }

    let mut imported = 0;
    let mut updated = 0;
    let existing_ids = state.db.get_provider_ids("hermes")?;

    for (name, config) in providers {
        // Validate: skip entries with empty name
        if name.trim().is_empty() {
            log::warn!("Skipping Hermes provider with empty name");
            continue;
        }

        if existing_ids.contains(&name) {
            match state.db.get_provider_by_id(&name, "hermes") {
                Ok(Some(existing)) => {
                    if existing.settings_config != config {
                        let mut provider = existing;
                        provider.settings_config = config;
                        if let Err(e) = state.db.save_provider("hermes", &provider) {
                            log::warn!(
                                "Failed to update Hermes provider '{name}' from live config: {e}"
                            );
                        } else {
                            updated += 1;
                            log::info!("Updated Hermes provider '{name}' from live config");
                        }
                    }
                }
                Ok(None) => {
                    log::warn!("Hermes provider '{name}' disappeared while importing live config")
                }
                Err(e) => log::warn!("Failed to look up Hermes provider '{name}': {e}"),
            }
            continue;
        }

        // Create provider
        let mut provider = Provider::with_id(name.clone(), name.clone(), config, None);
        provider.meta = Some(crate::provider::ProviderMeta {
            live_config_managed: Some(true),
            ..Default::default()
        });

        // Save to database
        if let Err(e) = state.db.save_provider("hermes", &provider) {
            log::warn!("Failed to import Hermes provider '{name}': {e}");
            continue;
        }

        imported += 1;
        log::info!("Imported Hermes provider '{name}' from live config");
    }

    Ok(imported + updated)
}

/// Remove a Hermes provider from live config
///
/// This removes a specific provider from ~/.hermes/config.yaml
/// without affecting other providers in the file.
fn remove_hermes_provider_from_live(provider_id: &str) -> Result<(), AppError> {
    use crate::hermes_config;

    // Check if Hermes config directory exists
    if !hermes_config::get_hermes_dir().exists() {
        log::debug!("Hermes config directory doesn't exist, skipping removal of '{provider_id}'");
        return Ok(());
    }

    hermes_config::remove_provider(provider_id)?;
    log::info!("Hermes provider '{provider_id}' removed from live config");

    Ok(())
}

/// Remove an OpenClaw provider from live config
///
/// This removes a specific provider from ~/.openclaw/openclaw.json
/// without affecting other providers in the file.
fn remove_openclaw_provider_from_live(provider_id: &str) -> Result<(), AppError> {
    use crate::openclaw_config;

    // Check if OpenClaw config directory exists
    if !openclaw_config::get_openclaw_dir().exists() {
        log::debug!("OpenClaw config directory doesn't exist, skipping removal of '{provider_id}'");
        return Ok(());
    }

    openclaw_config::remove_provider(provider_id)?;
    log::info!("OpenClaw provider '{provider_id}' removed from live config");

    Ok(())
}

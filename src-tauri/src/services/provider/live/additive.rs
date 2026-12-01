//! Additive-mode live configs: OpenCode, OpenClaw and Hermes (split out of `live.rs`, REF-23).

use super::*;

/// Remove an OpenCode provider from the live configuration
///
/// This is specific to OpenCode's additive mode - removing a provider
/// from the opencode.json file.
/// OpenCode uses additive mode - write one provider into opencode.json.
pub(super) fn write_opencode_provider_live(provider: &Provider) -> Result<(), AppError> {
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
            if config_to_write.get("npm").is_some() || config_to_write.get("options").is_some() {
                opencode_config::set_provider(&provider.id, config_to_write)?;
                log::info!(
                    "OpenCode provider '{}' written as raw JSON to live config",
                    provider.id
                );
            } else {
                return Err(AppError::from(crate::domain_err!(
                    crate::services::error::ProviderErrorKind::InvalidConfig,
                    "provider.opencodeInvalidLiveConfig",
                    id = provider.id
                )));
            }
        }
    }

    Ok(())
}

/// OpenClaw uses additive mode - write one provider into its config.
pub(super) fn write_openclaw_provider_live(provider: &Provider) -> Result<(), AppError> {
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
                return Err(AppError::from(crate::domain_err!(
                    crate::services::error::ProviderErrorKind::InvalidConfig,
                    "provider.openclawInvalidLiveConfig",
                    id = provider.id
                )));
            }
        }
    }

    Ok(())
}

pub(crate) fn write_hermes_provider_live(provider: &Provider) -> Result<(), AppError> {
    crate::hermes_config::set_provider(&provider.id, provider.settings_config.clone())?;
    log::debug!("Hermes provider '{}' written to live config", provider.id);
    Ok(())
}

pub(super) fn read_opencode_live_settings() -> Result<Value, AppError> {
    use crate::opencode_config::{get_opencode_config_path, read_opencode_config};

    let config_path = get_opencode_config_path();
    if !config_path.exists() {
        return Err(AppError::localized(
            "opencode.config.missing",
            crate::tr!("opencode.configMissing"),
        ));
    }

    let config = read_opencode_config()?;
    Ok(config)
}

pub(super) fn read_openclaw_live_settings() -> Result<Value, AppError> {
    use crate::openclaw_config::{get_openclaw_config_path, read_openclaw_config};

    let config_path = get_openclaw_config_path();
    if !config_path.exists() {
        return Err(AppError::localized(
            "openclaw.config.missing",
            crate::tr!("openclaw.configMissing"),
        ));
    }

    let config = read_openclaw_config()?;
    Ok(config)
}

pub(crate) fn read_hermes_live_settings() -> Result<Value, AppError> {
    let config_path = crate::hermes_config::get_hermes_config_path();
    if !config_path.exists() {
        return Err(AppError::localized(
            "hermes.config.missing",
            crate::tr!("hermes.configMissing"),
        ));
    }
    let yaml_config = crate::hermes_config::read_hermes_config()?;
    let config = crate::hermes_config::yaml_to_json(&yaml_config)?;
    Ok(config)
}

/// Additive-mode apps keep several providers side by side in one live config
/// file (REF-01): OpenCode, OpenClaw and Hermes.
pub(crate) trait AdditiveLive: Sync {
    /// The app this implements (checked against the registry in tests).
    // Justified: implemented by every app but only read by the registry consistency tests.
    #[cfg_attr(not(test), allow(dead_code))]
    fn app(&self) -> AppType;
    /// Provider ids currently present in the live config
    fn live_provider_ids(&self) -> Result<Vec<String>, AppError>;
    /// Remove one provider from the live config (no-op when the app isn't installed)
    fn remove_provider(&self, provider_id: &str) -> Result<(), AppError>;
    /// Add / replace one provider in the live config.
    fn write_provider(&self, provider: &Provider) -> Result<(), AppError>;
    /// Read the whole live config as JSON (error when it is missing).
    fn read_live_settings(&self) -> Result<Value, AppError>;
    /// "Remove from live config" action: take the provider out of the live
    /// file but keep it in the database. Defaults to [`Self::remove_provider`].
    fn remove_from_live_config(
        &self,
        _state: &AppState,
        provider_id: &str,
    ) -> Result<(), AppError> {
        self.remove_provider(provider_id)
    }
}

pub(crate) struct OpenCodeLive;
pub(crate) struct OpenClawLive;

impl AdditiveLive for OpenCodeLive {
    fn app(&self) -> AppType {
        AppType::OpenCode
    }
    fn live_provider_ids(&self) -> Result<Vec<String>, AppError> {
        Ok(crate::opencode_config::get_providers()?
            .keys()
            .cloned()
            .collect())
    }
    fn remove_provider(&self, provider_id: &str) -> Result<(), AppError> {
        remove_opencode_provider_from_live(provider_id)
    }
    fn write_provider(&self, provider: &Provider) -> Result<(), AppError> {
        write_opencode_provider_live(provider)
    }
    fn read_live_settings(&self) -> Result<Value, AppError> {
        read_opencode_live_settings()
    }
    /// OMO providers live in their own config file: clear the OMO "current"
    /// marker and rewrite (or delete) that file instead.
    fn remove_from_live_config(&self, state: &AppState, id: &str) -> Result<(), AppError> {
        let provider_category = state
            .db
            .get_provider_by_id(id, "opencode")?
            .and_then(|p| p.category);

        let omo_variant = match provider_category.as_deref() {
            Some("omo") => Some(&crate::services::omo::STANDARD),
            Some("omo-slim") => Some(&crate::services::omo::SLIM),
            _ => None,
        };
        if let Some(variant) = omo_variant {
            state
                .db
                .clear_omo_provider_current("opencode", id, variant.category)?;
            let still_has_current = state
                .db
                .get_current_omo_provider("opencode", variant.category)?
                .is_some();
            if still_has_current {
                crate::services::OmoService::write_config_to_file(state, variant)?;
            } else {
                crate::services::OmoService::delete_config_file(variant)?;
            }
        } else {
            remove_opencode_provider_from_live(id)?;
        }
        Ok(())
    }
}

impl AdditiveLive for OpenClawLive {
    fn app(&self) -> AppType {
        AppType::OpenClaw
    }
    fn live_provider_ids(&self) -> Result<Vec<String>, AppError> {
        Ok(crate::openclaw_config::get_providers()?
            .keys()
            .cloned()
            .collect())
    }
    fn remove_provider(&self, provider_id: &str) -> Result<(), AppError> {
        remove_openclaw_provider_from_live(provider_id)
    }
    fn write_provider(&self, provider: &Provider) -> Result<(), AppError> {
        write_openclaw_provider_live(provider)
    }
    fn read_live_settings(&self) -> Result<Value, AppError> {
        read_openclaw_live_settings()
    }
}

/// Remove a provider from an additive-mode app's live config (no-op for others).
pub(crate) fn remove_additive_provider_from_live(
    app_type: &AppType,
    provider_id: &str,
) -> Result<(), AppError> {
    match crate::services::app_registry::get(app_type).additive() {
        Some(live) => live.remove_provider(provider_id),
        None => Ok(()),
    }
}

pub(crate) fn remove_opencode_provider_from_live(provider_id: &str) -> Result<(), AppError> {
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
pub fn import_opencode_providers_from_live(state: &AppState) -> Result<usize, AppError> {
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
pub fn import_openclaw_providers_from_live(state: &AppState) -> Result<usize, AppError> {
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
pub fn import_hermes_providers_from_live(state: &AppState) -> Result<usize, AppError> {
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
pub fn remove_hermes_provider_from_live(provider_id: &str) -> Result<(), AppError> {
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
pub fn remove_openclaw_provider_from_live(provider_id: &str) -> Result<(), AppError> {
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

//! Common-config snippet merge/strip and effective live settings.

use super::*;

/// Structural merge / strip of the editor's config.toml text when the form
/// toggles "use common config". It has to be done here with toml_edit: the
/// frontend's smol-toml can only parse → merge → re-serialize the whole
/// document, which drops comments, reorders keys and emits empty parent
/// table headers (such as `[model_providers]`).
pub fn update_toml_common_config_snippet(
    config_toml: &str,
    snippet_toml: &str,
    enabled: bool,
) -> Result<String, AppError> {
    let trimmed = snippet_toml.trim();
    if trimmed.is_empty() {
        return Ok(config_toml.to_string());
    }

    let mut target_doc = if config_toml.trim().is_empty() {
        DocumentMut::new()
    } else {
        config_toml
            .parse::<DocumentMut>()
            .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?
    };
    let source_doc = trimmed
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex common config snippet: {e}")))?;

    if enabled {
        merge_toml_table_like(target_doc.as_table_mut(), source_doc.as_table());
    } else {
        remove_toml_table_like(target_doc.as_table_mut(), source_doc.as_table());
    }

    Ok(target_doc.to_string())
}

pub(super) fn settings_contain_common_config(
    app_type: &AppType,
    settings: &Value,
    snippet: &str,
) -> bool {
    let trimmed = snippet.trim();
    if trimmed.is_empty() {
        return false;
    }

    match common_config_format(app_type) {
        Some(CommonConfigFormat::JsonRoot) => match serde_json::from_str::<Value>(trimmed) {
            Ok(source) if source.is_object() => json_is_subset(settings, &source),
            _ => false,
        },
        Some(CommonConfigFormat::CodexToml) => {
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
        Some(CommonConfigFormat::JsonEnv) => match serde_json::from_str::<Value>(trimmed) {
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
        },
        None => false,
    }
}

/// The app's common-config snippet shape (adapter capability, CCS-608).
pub(super) fn common_config_format(app_type: &AppType) -> Option<CommonConfigFormat> {
    crate::services::provider::adapters::adapter_for(app_type).common_config_format()
}

pub(crate) fn provider_uses_common_config(
    app_type: &AppType,
    provider: &Provider,
    snippet: Option<&str>,
) -> bool {
    match provider
        .meta
        .as_ref()
        .and_then(|meta| meta.common_config_enabled)
    {
        Some(explicit) => explicit && snippet.is_some_and(|value| !value.trim().is_empty()),
        None => snippet.is_some_and(|value| {
            settings_contain_common_config(app_type, &provider.settings_config, value)
        }),
    }
}

pub(crate) fn remove_common_config_from_settings(
    app_type: &AppType,
    settings: &Value,
    snippet: &str,
) -> Result<Value, AppError> {
    let trimmed = snippet.trim();
    if trimmed.is_empty() {
        return Ok(settings.clone());
    }

    match common_config_format(app_type) {
        Some(CommonConfigFormat::JsonRoot) => {
            let source = serde_json::from_str::<Value>(trimmed)
                .map_err(|e| AppError::Message(format!("Invalid Claude common config: {e}")))?;
            let mut result = settings.clone();
            json_deep_remove(&mut result, &source);
            Ok(result)
        }
        Some(CommonConfigFormat::CodexToml) => {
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
            let source_doc = trimmed.parse::<DocumentMut>().map_err(|e| {
                AppError::Message(format!("Invalid Codex common config snippet: {e}"))
            })?;

            remove_toml_table_like(target_doc.as_table_mut(), source_doc.as_table());
            if let Some(obj) = result.as_object_mut() {
                obj.insert("config".to_string(), Value::String(target_doc.to_string()));
            }
            Ok(result)
        }
        Some(CommonConfigFormat::JsonEnv) => {
            let source = serde_json::from_str::<Value>(trimmed)
                .map_err(|e| AppError::Message(format!("Invalid Gemini common config: {e}")))?;
            let mut result = settings.clone();
            if let Some(env) = result.get_mut("env") {
                json_deep_remove(env, &source);
            }
            Ok(result)
        }
        None => Ok(settings.clone()),
    }
}

pub(super) fn apply_common_config_to_settings(
    app_type: &AppType,
    settings: &Value,
    snippet: &str,
) -> Result<Value, AppError> {
    let trimmed = snippet.trim();
    if trimmed.is_empty() {
        return Ok(settings.clone());
    }

    match common_config_format(app_type) {
        Some(CommonConfigFormat::JsonRoot) => {
            let source = serde_json::from_str::<Value>(trimmed)
                .map_err(|e| AppError::Message(format!("Invalid Claude common config: {e}")))?;
            let mut result = settings.clone();
            json_deep_merge(&mut result, &source);
            Ok(result)
        }
        Some(CommonConfigFormat::CodexToml) => {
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
            let source_doc = trimmed.parse::<DocumentMut>().map_err(|e| {
                AppError::Message(format!("Invalid Codex common config snippet: {e}"))
            })?;

            merge_toml_table_like(target_doc.as_table_mut(), source_doc.as_table());
            if let Some(obj) = result.as_object_mut() {
                obj.insert("config".to_string(), Value::String(target_doc.to_string()));
            }
            Ok(result)
        }
        Some(CommonConfigFormat::JsonEnv) => {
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
        None => Ok(settings.clone()),
    }
}

pub(crate) fn build_effective_settings_with_common_config(
    db: &Database,
    app_type: &AppType,
    provider: &Provider,
) -> Result<Value, AppError> {
    build_effective_settings_reporting(db, app_type, provider).map(|built| built.settings)
}

/// Effective settings plus what the common-config merge did (CCS-519).
pub(crate) struct EffectiveSettings {
    pub settings: Value,
    /// Set when the provider uses common config but merging it failed: the
    /// settings are then the provider's own, without the shared keys.
    pub merge_error: Option<String>,
    /// What the merge injected, when it was applied.
    pub injection: Option<crate::services::provider::injection::CommonConfigInjection>,
}

pub(crate) fn build_effective_settings_reporting(
    db: &Database,
    app_type: &AppType,
    provider: &Provider,
) -> Result<EffectiveSettings, AppError> {
    let snippet = db.get_config_snippet(app_type.as_str())?;
    let mut effective_settings = provider.settings_config.clone();
    let mut merge_error = None;
    let mut injection = None;

    if provider_uses_common_config(app_type, provider, snippet.as_deref()) {
        if let Some(snippet_text) = snippet.as_deref() {
            match apply_common_config_to_settings(app_type, &effective_settings, snippet_text) {
                Ok(settings) => {
                    injection = crate::services::provider::injection::compute_injection(
                        app_type,
                        &provider.settings_config,
                        snippet_text,
                    );
                    effective_settings = settings;
                }
                Err(err) => {
                    log::warn!(
                        "Failed to apply common config for {} provider '{}': {err}",
                        app_type.as_str(),
                        provider.id
                    );
                    merge_error = Some(err.to_string());
                }
            }
        }
    }

    if matches!(app_type, AppType::Claude) {
        apply_codex_oauth_claude_context_defaults(&mut effective_settings, provider);
        apply_kimi_for_coding_context_defaults(&mut effective_settings, provider);
    }

    Ok(EffectiveSettings {
        settings: effective_settings,
        merge_error,
        injection,
    })
}

pub(crate) fn write_live_with_common_config(
    db: &Database,
    app_type: &AppType,
    provider: &Provider,
) -> Result<(), AppError> {
    let mut warnings = Vec::new();
    write_live_with_common_config_and_user_keys(db, app_type, provider, None, &mut warnings)
}

/// User-owned entries of the current live file that `previous` (the provider
/// whose effective settings cc-switch last wrote; `None` when unknown) did
/// not declare itself (CCS-410). Shared by every path that rewrites an
/// exclusive live file: switch, editing the current provider and the startup
/// / post-import live sync. `None` for apps without user-key preservation, an
/// unreadable live file, or nothing to carry.
pub(crate) fn live_user_key_additions(
    db: &Database,
    app_type: &AppType,
    previous: Option<&Provider>,
) -> Option<Value> {
    if !crate::services::provider::ownership::preserves_user_keys(app_type) {
        return None;
    }
    let live = read_live_settings(app_type.clone()).ok()?;
    let previous_effective =
        previous.and_then(|p| build_effective_settings_with_common_config(db, app_type, p).ok());
    crate::services::provider::ownership::user_key_additions(
        app_type,
        &live,
        previous_effective.as_ref(),
    )
}

/// Rewrites the live file for `provider` while keeping the user-owned keys the
/// live file gained on top of what `previous` declared (CCS-410).
pub(crate) fn write_live_preserving_user_keys(
    db: &Database,
    app_type: &AppType,
    provider: &Provider,
    previous: Option<&Provider>,
) -> Result<(), AppError> {
    let additions = live_user_key_additions(db, app_type, previous);
    let mut warnings = Vec::new();
    write_live_with_common_config_and_user_keys(
        db,
        app_type,
        provider,
        additions.as_ref(),
        &mut warnings,
    )?;
    for warning in warnings {
        log::warn!("Live write for {}: {warning}", app_type.as_str());
    }
    Ok(())
}

/// Like [`write_live_with_common_config`], additionally carrying over the
/// user-owned keys computed by [`crate::services::provider::ownership::user_key_additions`]
/// (CCS-410; keys the provider declares itself win), and reporting a failed
/// common-config merge as `common_config_merge_failed:<provider id>` in
/// `warnings` instead of only logging it (CCS-519).
pub(crate) fn write_live_with_common_config_and_user_keys(
    db: &Database,
    app_type: &AppType,
    provider: &Provider,
    user_additions: Option<&Value>,
    warnings: &mut Vec<String>,
) -> Result<(), AppError> {
    let built = build_effective_settings_reporting(db, app_type, provider)?;
    if built.merge_error.is_some() {
        warnings.push(format!("common_config_merge_failed:{}", provider.id));
    }
    let mut effective_provider = provider.clone();
    effective_provider.settings_config = built.settings;
    if let Some(additions) = user_additions {
        crate::services::provider::ownership::overlay_user_keys(
            app_type,
            &mut effective_provider.settings_config,
            additions,
        );
    }

    if matches!(app_type, AppType::ClaudeDesktop) {
        crate::claude_desktop_config::apply_provider(db, &effective_provider)?;
        log::info!(
            "Claude Desktop 3P profile '{}' written for provider '{}'",
            crate::claude_desktop_config::PROFILE_ID,
            effective_provider.id
        );
        return Ok(());
    }

    write_live_snapshot(app_type, &effective_provider)?;
    // CCS-719: say when an organisation-managed file overrides what we wrote.
    warnings.extend(crate::managed_settings::switch_warnings(
        app_type,
        &effective_provider,
    ));

    // Remember what the snippet injected so switching away strips exactly
    // that (CCS-519). Bookkeeping only: a failure is logged, not fatal.
    if crate::services::provider::injection::tracks_injections(app_type) {
        if let Err(err) = crate::services::provider::injection::save_record(
            app_type,
            &provider.id,
            built.injection,
        ) {
            log::warn!(
                "Failed to record common-config keys injected for {} provider '{}': {err}",
                app_type.as_str(),
                provider.id
            );
        }
    }
    Ok(())
}

pub(crate) fn strip_common_config_from_live_settings(
    db: &Database,
    app_type: &AppType,
    provider: &Provider,
    live_settings: Value,
) -> Value {
    let snippet = match db.get_config_snippet(app_type.as_str()) {
        Ok(snippet) => snippet,
        Err(err) => {
            log::warn!(
                "Failed to load common config for {} while backfilling '{}': {err}",
                app_type.as_str(),
                provider.id
            );
            return restore_live_settings_for_provider_backfill(app_type, provider, live_settings);
        }
    };

    let backfill_settings = if provider_uses_common_config(app_type, provider, snippet.as_deref()) {
        // Prefer the record of what the last live write injected: a value the
        // provider set itself that happens to equal the common value survives
        // (CCS-519). Records from before CCS-519 do not exist: strip by value.
        let recorded = crate::services::provider::injection::load_record(app_type, &provider.id)
            .and_then(|record| {
                let mut settings = live_settings.clone();
                match crate::services::provider::injection::strip_recorded_injection(
                    app_type,
                    &mut settings,
                    &record,
                ) {
                    Ok(()) => Some(settings),
                    Err(err) => {
                        log::warn!(
                            "Failed to strip recorded common config for {} provider '{}': {err}",
                            app_type.as_str(),
                            provider.id
                        );
                        None
                    }
                }
            });
        match (recorded, snippet.as_deref()) {
            (Some(settings), _) => settings,
            (None, Some(snippet_text)) => {
                match remove_common_config_from_settings(app_type, &live_settings, snippet_text) {
                    Ok(settings) => settings,
                    Err(err) => {
                        log::warn!(
                            "Failed to strip common config for {} provider '{}': {err}",
                            app_type.as_str(),
                            provider.id
                        );
                        live_settings
                    }
                }
            }
            (None, None) => live_settings,
        }
    } else {
        live_settings
    };

    restore_live_settings_for_provider_backfill(app_type, provider, backfill_settings)
}

pub(super) fn restore_live_settings_for_provider_backfill(
    app_type: &AppType,
    provider: &Provider,
    live_settings: Value,
) -> Value {
    if matches!(app_type, AppType::Claude) {
        let mut settings = live_settings;
        strip_injected_codex_oauth_context_defaults(&mut settings, provider);
        strip_injected_kimi_for_coding_context_defaults(&mut settings, provider);
        return settings;
    }
    if matches!(app_type, AppType::GrokBuild) {
        let mut settings = live_settings;
        if let Err(err) = crate::grok_config::strip_grok_mcp_servers_from_settings(&mut settings) {
            log::warn!(
                "Failed to strip Grok Build mcp_servers while backfilling '{}': {err}",
                provider.id
            );
        }
        return settings;
    }
    if !matches!(app_type, AppType::Codex) {
        return live_settings;
    }

    let mut settings = live_settings;
    let restore_provider_token =
        crate::codex_config::should_restore_codex_provider_token_for_backfill(
            provider.category.as_deref(),
            &provider.settings_config,
        );
    if let Err(err) = crate::codex_config::restore_codex_settings_for_backfill(
        &mut settings,
        &provider.settings_config,
        restore_provider_token,
    ) {
        log::warn!(
            "Failed to restore Codex settings while backfilling '{}': {err}",
            provider.id
        );
    }

    // MCP servers are owned by the DB mcp_servers table; [mcp_servers] in live
    // is a projection. Strip it on backfill, otherwise deleted servers come
    // back with the provider snapshot (per-entry reconcile cannot clear orphans).
    if let Err(err) = crate::codex_config::strip_codex_mcp_servers_from_settings(&mut settings) {
        log::warn!(
            "Failed to strip mcp_servers while backfilling '{}': {err}",
            provider.id
        );
    }

    // The shared `custom` route injected by the unified-session switch only
    // belongs to the live config; strip it on backfill, otherwise the official
    // provider's stored config is polluted and cannot be restored when the
    // switch is turned off.
    if provider.category.as_deref() == Some("official") {
        if let Err(err) =
            crate::codex_config::strip_codex_unified_session_bucket_from_settings(&mut settings)
        {
            log::warn!(
                "Failed to strip unified session bucket while backfilling '{}': {err}",
                provider.id
            );
        }
    }

    // `modelCatalog` is a cc-switch–private field whose SSOT is the DB. Live's
    // `config.toml` only carries a lossy projection (`model_catalog_json` →
    // generated catalog file) that proxy takeover/restore cycles and Codex.app
    // config rewrites can drop, so `read_live_settings` may reconstruct it as
    // absent. Never let a switch-away backfill from Live erase the stored
    // mapping: prefer the DB provider's `modelCatalog`, falling back to whatever
    // Live reconstructed only when the DB has none.
    if let Some(stored_catalog) = provider.settings_config.get("modelCatalog") {
        if let Some(obj) = settings.as_object_mut() {
            obj.insert("modelCatalog".to_string(), stored_catalog.clone());
        }
    }

    settings
}

pub(crate) fn normalize_provider_common_config_for_storage(
    db: &Database,
    app_type: &AppType,
    provider: &mut Provider,
) -> Result<(), AppError> {
    let uses_common_config = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.common_config_enabled)
        .unwrap_or(false);

    if !uses_common_config {
        return Ok(());
    }

    let Some(snippet) = db.get_config_snippet(app_type.as_str())? else {
        return Ok(());
    };

    if snippet.trim().is_empty() {
        return Ok(());
    }

    match remove_common_config_from_settings(app_type, &provider.settings_config, &snippet) {
        Ok(settings) => provider.settings_config = settings,
        Err(err) => {
            log::warn!(
                "Failed to normalize common config before saving {} provider '{}': {err}",
                app_type.as_str(),
                provider.id
            );
        }
    }

    Ok(())
}

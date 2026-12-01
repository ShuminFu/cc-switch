//! Writing the current provider(s) of each app to live configuration.

use super::*;

/// Write live configuration snapshot for a provider
pub(crate) fn write_live_snapshot(app_type: &AppType, provider: &Provider) -> Result<(), AppError> {
    crate::services::provider::adapters::write_live_with_backup(app_type, provider)
}

/// Sync all providers to live configuration (for additive mode apps)
///
/// Writes all providers from the database to the live configuration file.
/// Used for OpenCode and other additive mode applications.
pub(super) fn sync_all_providers_to_live(
    state: &AppState,
    app_type: &AppType,
) -> Result<(), AppError> {
    let providers = state.db.get_all_providers(app_type.as_str())?;
    let mut synced_count = 0usize;

    for provider in providers.values() {
        if provider
            .meta
            .as_ref()
            .and_then(|meta| meta.live_config_managed)
            == Some(false)
        {
            continue;
        }

        if let Err(e) = write_live_with_common_config(state.db.as_ref(), app_type, provider) {
            log::warn!(
                "Failed to sync {:?} provider '{}' to live: {e}",
                app_type,
                provider.id
            );
            continue;
        }
        synced_count += 1;
    }

    log::info!("Synced {synced_count} {app_type:?} providers to live config");
    Ok(())
}

pub(crate) fn sync_current_provider_for_app_to_live(
    state: &AppState,
    app_type: &AppType,
) -> Result<(), AppError> {
    if app_type.is_additive_mode() {
        sync_all_providers_to_live(state, app_type)?;
    } else {
        let current_id = match crate::settings::get_effective_current_provider(&state.db, app_type)?
        {
            Some(id) => id,
            None => return Ok(()),
        };

        let providers = state.db.get_all_providers(app_type.as_str())?;
        if let Some(provider) = providers.get(&current_id) {
            // CCS-410: a re-sync must not drop keys the client app added.
            write_live_preserving_user_keys(state.db.as_ref(), app_type, provider, Some(provider))?;
        }
    }

    // This function means "sync this app to live", so MCP is re-projected for
    // this app only; a full sync_all_enabled would drag in broken live files
    // of unrelated apps. A projection failure is returned (not downgraded):
    // no changed DB state needs protecting here, the caller can retry.
    McpService::sync_enabled_for_app(state, app_type)?;

    Ok(())
}

pub(super) fn sync_current_provider_for_app_respecting_takeover(
    state: &AppState,
    app_type: &AppType,
) -> Result<(), AppError> {
    let current_id = match crate::settings::get_effective_current_provider(&state.db, app_type)? {
        Some(id) => id,
        None => return Ok(()),
    };

    let providers = state.db.get_all_providers(app_type.as_str())?;
    let Some(provider) = providers.get(&current_id) else {
        return Ok(());
    };

    let has_live_backup = crate::services::provider::has_live_backup(state, app_type);
    let live_taken_over = state
        .proxy_service
        .detect_takeover_in_live_config_for_app(app_type);

    // `enabled` is set only after takeover writes complete. During that
    // activation window, backup/live placeholders are the authoritative signal
    // that normal provider sync must not rewrite the managed live file.
    if has_live_backup || live_taken_over {
        if matches!(app_type, AppType::ClaudeDesktop) {
            write_live_with_common_config(state.db.as_ref(), app_type, provider)?;
        } else {
            futures::executor::block_on(
                state
                    .proxy_service
                    .update_live_backup_from_provider_inner(app_type.as_str(), provider),
            )
            .map_err(|e| AppError::Message(format!("更新 Live 备份失败: {e}")))?;
        }
        return Ok(());
    }

    // CCS-410: startup / post-import sync keeps user-owned live keys.
    write_live_preserving_user_keys(state.db.as_ref(), app_type, provider, Some(provider))
}

/// Sync current provider to live configuration
///
/// Uses the effective current provider id (checked to exist): the local
/// settings first, falling back to the database's is_current flag, so an id
/// made invalid by a config import falls back to the database.
///
/// For additive mode apps (OpenCode), all providers are synced instead of just the current one.
///
/// The caller holds every app's switch lock (CCS-1017); see
/// `ProviderService::sync_current_to_live`.
pub(crate) fn sync_current_to_live_locked(state: &AppState) -> Result<(), AppError> {
    // Sync providers based on mode. One broken app (e.g. an unparseable live
    // file) must not prevent the other apps, MCP and Skills from syncing —
    // especially after a cloud download has already replaced the database.
    let mut provider_failures: Vec<String> = Vec::new();
    for app_type in AppType::all() {
        let result = if crate::services::provider::adapters::adapter_for(&app_type).mode()
            == crate::services::provider::adapters::LiveMode::Additive
        {
            // Additive mode: sync ALL providers
            sync_all_providers_to_live(state, &app_type)
        } else {
            // Switch mode: sync only current provider. During proxy takeover,
            // update the restore backup instead of rewriting the taken-over
            // live file.
            sync_current_provider_for_app_respecting_takeover(state, &app_type)
        };
        if let Err(e) = result {
            log::warn!("同步 {app_type:?} 供应商到 Live 配置失败: {e}");
            provider_failures.push(format!("{}: {e}", app_type.as_str()));
        }
    }

    // MCP sync (best-effort per-app projection, failures aggregated inside).
    // The error is returned after the Skill sync: an MCP failure must not skip
    // the Skill sync, but the caller (config import / cloud restore) needs to
    // know the result is incomplete.
    let mcp_result = McpService::sync_all_enabled(state);

    // Skill sync
    for app_type in AppType::all() {
        if let Err(e) = crate::services::skill::SkillService::sync_to_app(&state.db, &app_type) {
            log::warn!("同步 Skill 到 {app_type:?} 失败: {e}");
            // Continue syncing other apps, don't abort
        }
    }

    if !provider_failures.is_empty() {
        let joined = provider_failures.join("; ");
        return Err(match mcp_result {
            Ok(()) => AppError::localized(
                "sync.live.partial_failure",
                format!("部分应用同步失败: {joined}"),
                format!("Some apps failed to sync: {joined}"),
            ),
            Err(mcp_err) => AppError::localized(
                "sync.live.partial_failure",
                format!("部分应用同步失败: {joined}; MCP: {mcp_err}"),
                format!("Some apps failed to sync: {joined}; MCP: {mcp_err}"),
            ),
        });
    }

    mcp_result
}

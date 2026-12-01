//! Provider switching (normal and takeover-aware) and live re-sync.
//!
//! Split out of `services/provider/mod.rs` (REF-07).

use super::*;

/// A provider whose row is corrupt (FIX-21) or whose key cannot be resolved on this
/// machine (FIX-27) must not be written to live configs.
pub(super) fn ensure_switchable(provider: &Provider) -> Result<(), AppError> {
    if let Some(what) = provider.load_error() {
        return Err(crate::database::corrupt_provider_error(&provider.id, what));
    }
    if provider.key_unavailable() {
        return Err(AppError::localized(
            "provider.keyUnavailable",
            crate::tr!("provider.keyUnavailable", id = provider.id),
        ));
    }
    Ok(())
}

/// Run blocking switch work without stalling an async runtime worker (FIX-25).
/// On a multi-thread runtime the worker hands its other tasks off first; elsewhere
/// (current-thread runtime, plain threads) the closure simply runs.
fn run_blocking<T>(f: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(f)
        }
        _ => f(),
    }
}

/// What a normal switch changes, captured before it starts (FIX-25).
struct SwitchUndo {
    local_current: Option<String>,
    db_current: Option<String>,
    live_files: Vec<(std::path::PathBuf, Option<Vec<u8>>)>,
    /// The current provider's row before the backfill overwrote it.
    backfilled: Option<Provider>,
    /// The `common_config_<app>` snippet before the switch: the backfill may
    /// sync it from live before the live write.
    common_config: Option<String>,
}

impl SwitchUndo {
    fn capture(state: &AppState, app_type: &AppType) -> Result<Self, AppError> {
        let live_files = crate::services::app_registry::get(app_type)
            .paths()
            .map(|p| p.files)
            .unwrap_or_default()
            .into_iter()
            .filter(|f| !f.is_dir())
            .map(|f| {
                let bytes = std::fs::read(&f).ok();
                (f, bytes)
            })
            .collect();
        Ok(Self {
            local_current: crate::settings::get_current_provider(app_type),
            db_current: state.db.get_current_provider(app_type.as_str())?,
            live_files,
            backfilled: None,
            common_config: state.db.get_config_snippet(app_type.as_str())?,
        })
    }

    /// Best effort: every step is attempted; failures are logged.
    fn rollback(self, state: &AppState, app_type: &AppType) {
        log::warn!("switch for {} failed; rolling back", app_type.as_str());
        for (path, bytes) in &self.live_files {
            let restored = match bytes {
                Some(b) => crate::config::atomic_write(path, b),
                None if path.exists() => {
                    std::fs::remove_file(path).map_err(|e| AppError::io(path, e))
                }
                None => Ok(()),
            };
            if let Err(e) = restored {
                log::error!("rollback: could not restore {}: {e}", path.display());
            }
        }
        if !app_type.is_additive_mode() {
            if let Err(e) =
                crate::settings::set_current_provider(app_type, self.local_current.as_deref())
            {
                log::error!("rollback: could not restore the current provider setting: {e}");
            }
            if let Some(prev) = &self.db_current {
                if let Err(e) = state.db.set_current_provider(app_type.as_str(), prev) {
                    log::error!("rollback: could not restore is_current: {e}");
                }
            }
        }
        if let Some(original) = &self.backfilled {
            if let Err(e) = state.db.save_provider(app_type.as_str(), original) {
                log::error!("rollback: could not restore the backfilled provider: {e}");
            }
        }
        match state.db.get_config_snippet(app_type.as_str()) {
            Ok(now) if now == self.common_config => {}
            _ => {
                if let Err(e) = state
                    .db
                    .set_config_snippet(app_type.as_str(), self.common_config.clone())
                {
                    log::error!("rollback: could not restore the common config snippet: {e}");
                }
            }
        }
    }
}

impl ProviderService {
    /// Switch to a provider
    ///
    /// Switch flow:
    /// 1. Validate target provider exists
    /// 2. Check if proxy takeover mode is active AND proxy server is running
    /// 3. If takeover mode active: hot-switch proxy target and refresh proxy-safe Live labels
    /// 4. If normal mode:
    ///    a. **Backfill mechanism**: Backfill current live config to current provider
    ///    b. Update local settings current_provider_xxx (device-level)
    ///    c. Update database is_current (as default for new devices)
    ///    d. Write target provider config to live files
    ///    e. Sync MCP configuration
    pub async fn switch(
        state: &AppState,
        app_type: AppType,
        id: &str,
    ) -> Result<SwitchResult, AppError> {
        // Provider switches and takeover toggles both mutate live config and the
        // restore backup. Serialize every switch per app (FIX-25: not only the
        // takeover-capable ones), then decide from the locked current state so a
        // just-started takeover cannot be overwritten by a normal live write.
        let app = crate::services::app_registry::get(&app_type);
        let _switch_guard = state
            .proxy_service
            .lock_switch_for_app(app_type.as_str())
            .await;

        // Check if provider exists (read under the lock)
        let providers = state.db.get_all_providers(app_type.as_str())?;
        let _provider = providers.get(id).ok_or_else(|| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::NotFound,
                "provider.notFoundId",
                id
            ))
        })?;
        ensure_switchable(_provider)?;

        // Claude Desktop profiles and OpenCode's OMO / OMO Slim providers are
        // switched through their own exclusive path (see `AppLive::switches_directly`).
        if app.live().switches_directly(_provider) {
            return run_blocking(|| Self::switch_normal(state, app_type, id, &providers));
        }

        // Backup or live placeholders mean the live file is owned by proxy
        // takeover, even if the proxy server is temporarily stopped or is in the
        // activation window before enabled=true is committed. FIX-25: a DB error
        // here aborts the switch; reading it as "not taken over" would write over
        // a taken-over live file.
        let is_app_taken_over =
            crate::commands::run_blocking(|| state.db.get_live_backup_sync(app_type.as_str()))?
                .is_some();
        let live_taken_over = state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app_type);

        let should_hot_switch = is_app_taken_over || live_taken_over;

        // Block switching to official providers when proxy takeover is active.
        // Using a proxy with official APIs (Anthropic/OpenAI/Google) may cause account bans.
        if should_hot_switch
            && _provider.category.as_deref() == Some("official")
            && !official_provider_supports_proxy_takeover(&app_type, _provider)
        {
            return Err(AppError::localized(
                "switch.official_blocked_by_proxy",
                crate::tr!("switch.officialBlockedByProxy"),
            ));
        }

        if should_hot_switch {
            // Proxy takeover mode: hot-switch without restoring upstream Live config.
            // The proxy layer may still refresh proxy-safe Live fields so client labels
            // follow the selected provider while endpoints remain local.
            log::info!(
                "代理接管模式：热切换 {} 的目标供应商为 {}",
                app_type.as_str(),
                id
            );

            state
                .proxy_service
                .hot_switch_provider_inner(app_type.as_str(), id)
                .await
                .map_err(|e| {
                    AppError::from(crate::domain_err!(
                        crate::services::error::ProviderErrorKind::LiveSync,
                        "provider.hotSwitchFailed",
                        e
                    ))
                })?;

            // The proxy server will route requests to the new provider via is_current.
            // MCP sync is intentionally skipped while Live config is owned by takeover.
            return Ok(SwitchResult::default());
        }

        // Normal mode: full switch with Live config write
        run_blocking(|| Self::switch_normal(state, app_type, id, &providers))
    }

    /// Normal switch flow (non-proxy mode)
    pub(super) fn switch_normal(
        state: &AppState,
        app_type: AppType,
        id: &str,
        providers: &indexmap::IndexMap<String, Provider>,
    ) -> Result<SwitchResult, AppError> {
        let provider = providers.get(id).ok_or_else(|| {
            AppError::from(crate::domain_err!(
                crate::services::error::ProviderErrorKind::NotFound,
                "provider.notFoundId",
                id
            ))
        })?;

        let live = crate::services::app_registry::get(&app_type).live();

        // OMO ↔ OMO Slim are mutually exclusive; activating one removes the other's config file.
        if let Some(enable) = live.omo_variant(provider.category.as_deref()) {
            let disable = crate::services::omo::counterpart(enable);
            state
                .db
                .set_omo_provider_current(app_type.as_str(), id, enable.category)?;
            crate::services::OmoService::write_config_to_file(state, enable)?;
            let _ = crate::services::OmoService::delete_config_file(disable);
            return Ok(SwitchResult::default());
        }

        let mut result = SwitchResult::default();
        #[cfg(test)]
        let _in_flight = test_hooks::enter_switch_normal(id);

        // FIX-25: everything below is undone if a later step fails, so a failed
        // switch leaves the DB, the device settings and the live files as they were.
        let mut undo = SwitchUndo::capture(state, &app_type)?;

        // Backfill: Backfill current live config to current provider
        // Use effective current provider (validated existence) to ensure backfill targets valid provider
        let current_id = crate::settings::get_effective_current_provider(&state.db, &app_type)?;

        if let Some(current_id) = current_id {
            if current_id != id {
                // Additive mode apps - all providers coexist in the same file,
                // no backfill needed (backfill is for exclusive mode apps like Claude/Codex/Gemini)
                if !app_type.is_additive_mode() {
                    // Only backfill when switching to a different provider
                    if let Ok(live_config) = read_live_settings(app_type.clone()) {
                        // FIX-21: a corrupt row is read-only; never backfill into it.
                        if let Some(mut current_provider) = providers
                            .get(&current_id)
                            .filter(|p| p.load_error().is_none())
                            .cloned()
                        {
                            // 切走前先把 live 里的可共享改动（含用户直接在应用内
                            // 装插件/加 hook/改偏好）同步进通用配置片段，再做剥离回填。
                            // 详见 sync_common_config_snippet_from_live 的文档。
                            Self::sync_common_config_snippet_from_live(
                                state,
                                &app_type,
                                &current_provider,
                                &live_config,
                                &mut result,
                            );

                            current_provider.settings_config =
                                strip_common_config_from_live_settings(
                                    state.db.as_ref(),
                                    &app_type,
                                    &current_provider,
                                    live_config,
                                );
                            let original = providers.get(&current_id).cloned();
                            if let Err(e) =
                                state.db.save_provider(app_type.as_str(), &current_provider)
                            {
                                log::warn!("Backfill failed: {e}");
                                result
                                    .warnings
                                    .push(format!("backfill_failed:{current_id}"));
                            } else {
                                undo.backfilled = original;
                            }
                        }
                    }
                }
            }
        }

        let committed = (|| -> Result<(), AppError> {
            // Additive mode apps skip setting is_current (no such concept)
            if !app_type.is_additive_mode() {
                // Update local settings (device-level, takes priority)
                crate::settings::set_current_provider(&app_type, Some(id))?;

                // Update database is_current (as default for new devices)
                state.db.set_current_provider(app_type.as_str(), id)?;
            }

            // Sync to live (write_gemini_live handles security flag internally for Gemini)
            write_live_with_common_config(state.db.as_ref(), &app_type, provider)?;
            #[cfg(test)]
            test_hooks::after_live_write()?;
            Ok(())
        })();
        if let Err(e) = committed {
            undo.rollback(state, &app_type);
            return Err(e);
        }
        // Per-app follow-up of a switch (e.g. Hermes points its top-level
        // `model:` section at the provider's first declared model).
        live.after_switch(provider, &mut result.warnings);

        // For additive-mode providers that were DB-only (live_config_managed == Some(false)),
        // flip the flag to true now that the provider has been successfully written to the live
        // file. This ensures sync_all_providers_to_live() will include it on future syncs.
        //
        // If persisting the marker fails, roll back the just-written live config so we don't leave
        // the provider in a silent inconsistent state (present in live, but still marked DB-only).
        if app_type.is_additive_mode() && Self::provider_live_config_managed(provider) != Some(true)
        {
            let mut updated = provider.clone();
            Self::set_provider_live_config_managed(&mut updated, true);
            if let Err(e) = state.db.save_provider(app_type.as_str(), &updated) {
                let rollback_result =
                    super::live::remove_additive_provider_from_live(&app_type, &provider.id);

                match rollback_result {
                    Ok(()) => {
                        return Err(AppError::from(crate::domain_err!(
                            crate::services::error::ProviderErrorKind::LiveSync,
                            "provider.persistManagedRolledBack",
                            id = provider.id,
                            e
                        )));
                    }
                    Err(rollback_err) => {
                        return Err(AppError::from(crate::domain_err!(
                            crate::services::error::ProviderErrorKind::LiveSync,
                            "provider.persistManagedRollbackFailed",
                            id = provider.id,
                            e,
                            rollback_err
                        )));
                    }
                }
            }
        }

        // 切换重写了目标应用的 live，只重投影该应用的 MCP（Codex 的
        // [mcp_servers] 与 live 同文件，整体替换后必须补回；其余应用的
        // MCP 文件独立于 live，投影是幂等维护）。不用全量 sync_all_enabled：
        // 无关应用的 live 损坏（如 ~/.claude.json 坏 JSON）不该阻断切换。
        // 走到这里 DB is_current 与 live 都已落盘，切换事实上已成功；
        // 投影失败上抛会让前端报"切换失败"制造分裂假象，故降级为警告
        // （MCP 投影可自愈：下次切换 / 任一 MCP 启停都会重新投影）。
        if let Err(err) = crate::services::app_registry::get(&app_type).sync_mcp(state) {
            log::warn!("切换供应商后重投影 {app_type:?} MCP 失败（将在下次同步时自愈）: {err}");
        }

        Ok(result)
    }

    /// Sync current provider to live configuration (re-export)
    pub async fn sync_current_to_live(state: &AppState) -> Result<(), AppError> {
        sync_current_to_live(state).await
    }

    pub async fn sync_current_provider_for_app(
        state: &AppState,
        app_type: AppType,
    ) -> Result<(), AppError> {
        if app_type.is_additive_mode() {
            return sync_current_provider_for_app_to_live(state, &app_type);
        }

        let current_id =
            match crate::settings::get_effective_current_provider(&state.db, &app_type)? {
                Some(id) => id,
                None => return Ok(()),
            };

        let providers = state.db.get_all_providers(app_type.as_str())?;
        let Some(provider) = providers.get(&current_id) else {
            return Ok(());
        };

        // FIX-25: a DB error is not "no backup".
        let has_live_backup =
            crate::commands::run_blocking(|| state.db.get_live_backup_sync(app_type.as_str()))?
                .is_some();

        let live_taken_over = state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app_type);

        // See the save path above: backup/placeholders are the ownership signal
        // here, not just proxy_config.enabled.
        if has_live_backup || live_taken_over {
            if crate::services::app_registry::get(&app_type)
                .live()
                .bypasses_takeover_backup()
            {
                write_live_with_common_config(state.db.as_ref(), &app_type, provider)?;
                return Ok(());
            }

            state
                .proxy_service
                .update_live_backup_from_provider(app_type.as_str(), provider)
                .await
                .map_err(|e| {
                    AppError::from(crate::domain_err!(
                        crate::services::error::ProviderErrorKind::LiveSync,
                        "provider.updateLiveBackupFailed",
                        e
                    ))
                })?;
            return Ok(());
        }

        sync_current_provider_for_app_to_live(state, &app_type)
    }
}

#[cfg(test)]
pub(super) mod test_hooks {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    thread_local! {
        /// Fail a switch right after its live write (rollback tests).
        pub static FAIL_AFTER_LIVE_WRITE: Cell<bool> = const { Cell::new(false) };
    }
    /// Delay inside `switch_normal` and concurrency high-water mark (lock tests).
    pub static DELAY_MS: AtomicU64 = AtomicU64::new(0);
    pub static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
    pub static MAX_IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

    /// Only switches to ids starting with this prefix are tracked, so unrelated
    /// tests running in parallel do not disturb the counters.
    pub const TRACKED_PREFIX: &str = "fix25-";

    pub fn enter_switch_normal(id: &str) -> Option<InFlight> {
        if !id.starts_with(TRACKED_PREFIX) {
            return None;
        }
        let now = IN_FLIGHT.fetch_add(1, Ordering::SeqCst) + 1;
        MAX_IN_FLIGHT.fetch_max(now, Ordering::SeqCst);
        let ms = DELAY_MS.load(Ordering::SeqCst);
        // In 10 ms steps so the QA-12 sleep check can read the bound.
        for _ in 0..ms.div_ceil(10) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Some(InFlight)
    }

    pub struct InFlight;
    impl Drop for InFlight {
        fn drop(&mut self) {
            IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub fn after_live_write() -> Result<(), crate::error::AppError> {
        if FAIL_AFTER_LIVE_WRITE.with(|f| f.get()) {
            return Err(crate::error::AppError::Message(
                "injected live write failure".into(),
            ));
        }
        Ok(())
    }
}

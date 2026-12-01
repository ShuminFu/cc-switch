//! Provider service module
//!
//! Handles provider CRUD operations, switching, and configuration management.

pub mod adapters;
mod common_config;
mod endpoints;
mod gemini_auth;
mod injection;
mod live;
mod ownership;
#[cfg(test)]
pub(crate) mod pipeline_tests;
pub mod post_switch;
mod preview;
#[cfg(test)]
mod tests;
mod universal;
mod usage;
mod validation;

use indexmap::IndexMap;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::app_config::AppType;
use crate::database::{validate_cost_multiplier, validate_pricing_source};
use crate::error::AppError;
use crate::provider::{Provider, UsageResult};
use crate::services::mcp::McpService;
use crate::settings::CustomEndpoint;
use crate::store::AppState;

// Re-export sub-module functions for external access
pub use live::{
    import_default_config, read_live_settings, should_import_default_config_on_startup,
    update_toml_common_config_snippet,
};
pub use post_switch::{SwitchContext, SwitchOutcome};
pub(crate) use preview::preview_file;
pub(crate) use preview::unified_diff;
pub use preview::SwitchPreview;
pub use preview::SwitchPreviewFile;

// Internal re-exports (pub(crate))
use live::live_user_key_additions;
pub(crate) use live::sanitize_claude_settings_for_live;
pub(crate) use live::{
    build_effective_settings_with_common_config, normalize_provider_common_config_for_storage,
    provider_exists_in_live_config, strip_common_config_from_live_settings,
    sync_current_provider_for_app_to_live, write_live_preserving_user_keys,
    write_live_with_common_config, write_live_with_common_config_and_user_keys,
};

// Internal re-exports
use adapters::AppAdapter as _;
use live::write_gemini_live;
use usage::validate_usage_script;

/// Imports the providers of OpenCode's live config (CCS-1202: the adapter
/// owns the per-app import).
pub fn import_opencode_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    adapters::OpenCodeAdapter.import_from_live(state)
}

/// Imports the providers of OpenClaw's live config.
pub fn import_openclaw_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    adapters::OpenClawAdapter.import_from_live(state)
}

/// Imports the providers of Hermes' live config.
pub fn import_hermes_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    adapters::HermesAdapter.import_from_live(state)
}

/// The built-in Codex official provider is safe to select during takeover:
/// Codex keeps ownership of its ChatGPT login and the proxy only forwards the
/// authenticated request. Other official providers retain the existing block.
pub fn official_provider_supports_proxy_takeover(app_type: &AppType, provider: &Provider) -> bool {
    matches!(app_type, AppType::Codex)
        && crate::proxy::providers::is_codex_official_provider(provider)
}

/// 统一会话开关变更后，立即按新开关状态重写当前官方 Codex 供应商的
/// live 配置，使开关即时生效（无需等下一次切换）。
/// 当前供应商非官方（或不存在）时为 no-op：注入只作用于官方配置，
/// 第三方 live 配置不受开关影响。
pub fn reapply_current_codex_official_live(state: &AppState) -> Result<bool, AppError> {
    let current_id = ProviderService::current(state, AppType::Codex)?;
    if current_id.is_empty() {
        return Ok(false);
    }
    let providers = state.db.get_all_providers(AppType::Codex.as_str())?;
    let Some(provider) = providers.get(&current_id) else {
        return Ok(false);
    };
    if provider.category.as_deref() != Some("official") {
        return Ok(false);
    }

    // 代理接管期间 live 归代理所有（开启代理时官方供应商只警告不拦截，
    // 二者可以共存）。与切换/保存路径一致：以 backup/占位符为所有权信号，
    // 只更新备份，注入后的配置由接管释放时的恢复路径落盘。
    let has_live_backup = has_live_backup(state, &AppType::Codex);
    let live_taken_over = state
        .proxy_service
        .detect_takeover_in_live_config_for_app(&AppType::Codex);
    if has_live_backup || live_taken_over {
        futures::executor::block_on(
            state
                .proxy_service
                .update_live_backup_from_provider(AppType::Codex.as_str(), provider),
        )
        .map_err(|e| AppError::Message(format!("更新 Live 备份失败: {e}")))?;
        return Ok(true);
    }

    live::write_live_with_common_config(&state.db, &AppType::Codex, provider)?;
    // 重写 live 会整体替换 config.toml（有意设计），[mcp_servers] 随之丢失，
    // 写完必须立刻从 DB 重新投影启用的 MCP。只投影 Codex 而非
    // sync_all_enabled：后者按 AppType::all() 顺序逐应用短路，排在 Codex
    // 前面的无关应用 live 损坏（如 ~/.claude.json 坏 JSON）会阻断 Codex
    // 的重投影，让刚被清掉的 [mcp_servers] 无人补回。
    // 投影失败降级为警告：走到这里 live 已按新开关状态落盘，开关事实上
    // 已生效；若把错误上抛，save_settings 会回滚开关设置，制造"设置=旧值、
    // live=新桶"的会话分裂——正是该回滚要防止的状态。MCP 投影可自愈
    // （下次切换 / 任一 MCP 启停操作都会重新投影）。
    if let Err(err) = McpService::sync_enabled_for_app(state, &AppType::Codex) {
        log::warn!("统一会话开关重写 live 后重投影 Codex MCP 失败（将在下次同步时自愈）: {err}");
    }
    Ok(true)
}

/// Takes the per-app switch lock from synchronous code (the switch
/// pipeline, revert, live re-syncs).
pub(crate) fn lock_switch_blocking(
    state: &AppState,
    app_type: &AppType,
) -> tokio::sync::OwnedMutexGuard<()> {
    futures::executor::block_on(state.proxy_service.lock_switch_for_app(app_type.as_str()))
}

/// Takes the switch locks of `apps` in [`AppType::all`] order (the one order
/// every multi-app lock holder uses, so two of them cannot deadlock).
pub(crate) fn lock_switches_blocking(
    state: &AppState,
    apps: &[AppType],
) -> Vec<tokio::sync::OwnedMutexGuard<()>> {
    AppType::all()
        .filter(|app| apps.contains(app))
        .map(|app| lock_switch_blocking(state, &app))
        .collect()
}

/// [`lock_switches_blocking`] for async callers: every app's switch lock
/// (CCS-1017: a sync apply holds them across the import and the live sync).
pub(crate) async fn lock_all_switches(
    proxy: &crate::services::ProxyService,
) -> Vec<tokio::sync::OwnedMutexGuard<()>> {
    let mut guards = Vec::new();
    for app in AppType::all() {
        guards.push(proxy.lock_switch_for_app(app.as_str()).await);
    }
    guards
}

/// Whether the proxy keeps a restore backup of the app's live config (the
/// live files are then owned by proxy takeover).
pub(crate) fn has_live_backup(state: &AppState, app_type: &AppType) -> bool {
    futures::executor::block_on(state.db.get_live_backup(app_type.as_str()))
        .ok()
        .flatten()
        .is_some()
}

/// A rewrite of an app's live files that does not change its current
/// provider (sync apply, import, edit): the state before it, recorded in
/// the history with the state after it (CCS-1016).
pub(crate) struct LiveRewrite {
    app: AppType,
    current: Option<String>,
    paths: Vec<std::path::PathBuf>,
    before: crate::services::switch_history::FilesState,
}

impl LiveRewrite {
    pub(crate) fn begin(state: &AppState, app: AppType) -> Self {
        let current = crate::settings::get_effective_current_provider(&state.db, &app)
            .ok()
            .flatten();
        let paths = crate::services::switch_history::tracked_paths(&app);
        let before = crate::services::switch_history::FilesState::capture(&paths);
        Self {
            app,
            current,
            paths,
            before,
        }
    }

    /// Records the change (if any file or the current provider changed)
    /// and runs the post-switch hook for it.
    pub(crate) fn finish(self, state: &AppState, ctx: &SwitchContext) -> Option<SwitchOutcome> {
        let after = crate::services::switch_history::FilesState::capture(&self.paths);
        let current = crate::settings::get_effective_current_provider(&state.db, &self.app)
            .ok()
            .flatten();
        let entry = crate::services::switch_history::record_change(
            state,
            &self.app,
            crate::services::switch_history::SwitchHistoryKind::Switch,
            ctx,
            self.current.as_deref(),
            current.as_deref(),
            &self.before,
            &after,
        )?;
        let outcome = SwitchOutcome {
            app: self.app,
            from_id: self.current,
            to_id: current,
            source: ctx.source,
            hot: false,
            warnings: Vec::new(),
            entry: Some(entry),
        };
        post_switch::after_switch(state, &outcome);
        Some(outcome)
    }
}

/// Provider business logic service
pub struct ProviderService;

/// Result of a provider switch operation, including any non-fatal warnings
#[derive(Debug, serde::Serialize, Default)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchResult {
    pub warnings: Vec<String>,
    /// The history entry the switch recorded, for an immediate undo
    /// (CCS-1305); `None` when nothing changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub history_entry_id: Option<String>,
}

impl ProviderService {
    fn normalize_provider_if_claude(app_type: &AppType, provider: &mut Provider) {
        if matches!(app_type, AppType::Claude) {
            let mut v = provider.settings_config.clone();
            if normalize_claude_models_in_value(&mut v) {
                provider.settings_config = v;
            }
        }
    }

    /// Check whether a provider exists in live config, tolerating parse errors
    /// only for providers that are explicitly marked as DB-only.
    fn check_live_config_exists(
        app_type: &AppType,
        provider_id: &str,
        live_config_managed: Option<bool>,
    ) -> Result<bool, AppError> {
        if live_config_managed == Some(false) {
            Ok(provider_exists_in_live_config(app_type, provider_id).unwrap_or(false))
        } else {
            provider_exists_in_live_config(app_type, provider_id)
        }
    }

    fn provider_live_config_managed(provider: &Provider) -> Option<bool> {
        provider
            .meta
            .as_ref()
            .and_then(|meta| meta.live_config_managed)
    }

    fn set_provider_live_config_managed(provider: &mut Provider, managed: bool) {
        provider
            .meta
            .get_or_insert_with(Default::default)
            .live_config_managed = Some(managed);
    }

    fn normalize_usage_script_credential_overrides(app_type: &AppType, provider: &mut Provider) {
        let current_credentials = provider.resolve_usage_credentials(app_type);

        let Some(usage_script) = provider
            .meta
            .as_mut()
            .and_then(|meta| meta.usage_script.as_mut())
        else {
            return;
        };

        if usage_script.template_type.as_deref() == Some("token_plan") {
            return;
        }

        if usage_script.api_key.as_deref().is_some_and(|api_key| {
            Self::should_clear_usage_api_key_override(api_key, &current_credentials)
        }) {
            usage_script.api_key = None;
        }

        if usage_script.base_url.as_deref().is_some_and(|base_url| {
            Self::should_clear_usage_base_url_override(base_url, &current_credentials)
        }) {
            usage_script.base_url = None;
        }
    }

    fn should_clear_usage_api_key_override(
        script_api_key: &str,
        current_credentials: &(String, String),
    ) -> bool {
        let candidate = script_api_key.trim();
        if candidate.is_empty() {
            return true;
        }

        let matches_provider_key = |api_key: &str| {
            let api_key = api_key.trim();
            !api_key.is_empty() && api_key == candidate
        };

        matches_provider_key(&current_credentials.1)
    }

    fn should_clear_usage_base_url_override(
        script_base_url: &str,
        current_credentials: &(String, String),
    ) -> bool {
        let candidate = Self::normalize_usage_base_url_for_compare(script_base_url);
        if candidate.is_empty() {
            return true;
        }

        let matches_provider_base_url = |base_url: &str| {
            let base_url = Self::normalize_usage_base_url_for_compare(base_url);
            !base_url.is_empty() && base_url == candidate
        };

        matches_provider_base_url(&current_credentials.0)
    }

    fn normalize_usage_base_url_for_compare(base_url: &str) -> String {
        base_url.trim().trim_end_matches('/').to_string()
    }

    /// List all providers for an app type
    pub fn list(
        state: &AppState,
        app_type: AppType,
    ) -> Result<IndexMap<String, Provider>, AppError> {
        state.db.get_all_providers(app_type.as_str())
    }

    /// Get current provider ID
    ///
    /// 使用有效的当前供应商 ID（验证过存在性）。
    /// 优先从本地 settings 读取，验证后 fallback 到数据库的 is_current 字段。
    /// 这确保了云同步场景下多设备可以独立选择供应商，且返回的 ID 一定有效。
    ///
    /// 对于累加模式应用（OpenCode, OpenClaw），不存在"当前供应商"概念，直接返回空字符串。
    pub fn current(state: &AppState, app_type: AppType) -> Result<String, AppError> {
        // Additive mode apps have no "current" provider concept
        if app_type.is_additive_mode() {
            return Ok(String::new());
        }
        crate::settings::get_effective_current_provider(&state.db, &app_type)
            .map(|opt| opt.unwrap_or_default())
    }

    /// Add a new provider
    pub fn add(
        state: &AppState,
        app_type: AppType,
        provider: Provider,
        add_to_live: bool,
    ) -> Result<bool, AppError> {
        let mut provider = provider;
        // Normalize Claude model keys
        Self::normalize_provider_if_claude(&app_type, &mut provider);
        Self::validate_provider_settings(&app_type, &provider)?;
        normalize_provider_common_config_for_storage(state.db.as_ref(), &app_type, &mut provider)?;
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);
        if app_type.is_additive_mode() {
            Self::set_provider_live_config_managed(&mut provider, add_to_live);
        }

        // Save to database
        state.db.save_provider(app_type.as_str(), &provider)?;

        // Additive mode apps (OpenCode, OpenClaw): optionally write to live config.
        if app_type.is_additive_mode() {
            // OMO / OMO Slim providers use exclusive mode and write to dedicated config file.
            if matches!(app_type, AppType::OpenCode)
                && matches!(provider.category.as_deref(), Some("omo") | Some("omo-slim"))
            {
                // Do not auto-enable newly added OMO / OMO Slim providers.
                // Users must explicitly switch/apply an OMO provider to activate it.
                return Ok(true);
            }
            if !add_to_live {
                return Ok(true);
            }
            write_live_with_common_config(state.db.as_ref(), &app_type, &provider)?;
            return Ok(true);
        }

        // For other apps: Check if sync is needed (if this is current provider, or no current provider)
        let current = state.db.get_current_provider(app_type.as_str())?;
        if current.is_none() {
            // No current provider, set as current and sync
            state
                .db
                .set_current_provider(app_type.as_str(), &provider.id)?;
            write_live_with_common_config(state.db.as_ref(), &app_type, &provider)?;
        }

        Ok(true)
    }

    /// Update a provider
    pub fn update(
        state: &AppState,
        app_type: AppType,
        original_id: Option<&str>,
        provider: Provider,
    ) -> Result<bool, AppError> {
        let mut provider = provider;
        let original_id = original_id.unwrap_or(provider.id.as_str()).to_string();
        let provider_id_changed = original_id != provider.id;
        let existing_provider = state
            .db
            .get_provider_by_id(&original_id, app_type.as_str())?;
        // Normalize Claude model keys
        Self::normalize_provider_if_claude(&app_type, &mut provider);
        Self::validate_provider_settings(&app_type, &provider)?;
        normalize_provider_common_config_for_storage(state.db.as_ref(), &app_type, &mut provider)?;
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);

        if provider_id_changed {
            if !app_type.is_additive_mode() {
                return Err(AppError::Message(
                    "Only additive-mode providers support changing provider key".to_string(),
                ));
            }

            let Some(existing_provider) = existing_provider else {
                return Err(AppError::Message(format!(
                    "Original provider '{}' does not exist in app '{}'",
                    original_id,
                    app_type.as_str()
                )));
            };

            // OMO / OMO Slim providers are activated via a dedicated current-state mechanism
            // (set_omo_provider_current) that is NOT captured by provider_exists_in_live_config,
            // which only checks opencode.json. A rename would orphan that current-state marker
            // and silently break subsequent OMO file syncs. Block it unconditionally.
            if matches!(app_type, AppType::OpenCode)
                && matches!(
                    existing_provider.category.as_deref(),
                    Some("omo") | Some("omo-slim")
                )
            {
                return Err(AppError::Message(
                    "Provider key cannot be changed for OMO/OMO Slim providers".to_string(),
                ));
            }

            let original_in_live = Self::check_live_config_exists(
                &app_type,
                &original_id,
                Self::provider_live_config_managed(&existing_provider),
            )?;
            if original_in_live {
                return Err(AppError::Message(
                    "Provider key cannot be changed after the provider has been added to the app config"
                        .to_string(),
                ));
            }

            let next_id_in_live = Self::check_live_config_exists(
                &app_type,
                &provider.id,
                Self::provider_live_config_managed(&existing_provider),
            )?;
            if state
                .db
                .get_provider_by_id(&provider.id, app_type.as_str())?
                .is_some()
                || next_id_in_live
            {
                return Err(AppError::Message(format!(
                    "Provider '{}' already exists in app '{}'",
                    provider.id,
                    app_type.as_str()
                )));
            }

            Self::set_provider_live_config_managed(&mut provider, false);
            state.db.save_provider(app_type.as_str(), &provider)?;
            state.db.delete_provider(app_type.as_str(), &original_id)?;

            if crate::settings::get_current_provider(&app_type).as_deref() == Some(&original_id) {
                crate::settings::set_current_provider(&app_type, Some(provider.id.as_str()))?;
            }

            return Ok(true);
        }

        // Additive mode apps (OpenCode, OpenClaw): only sync to live when the provider
        // already exists in live config. Editing a DB-only provider must not auto-add it.
        if app_type.is_additive_mode() {
            let omo_variant = if matches!(app_type, AppType::OpenCode) {
                match provider.category.as_deref() {
                    Some("omo") => Some(&crate::services::omo::STANDARD),
                    Some("omo-slim") => Some(&crate::services::omo::SLIM),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(variant) = omo_variant {
                let is_current = state.db.is_omo_provider_current(
                    app_type.as_str(),
                    &provider.id,
                    variant.category,
                )?;
                if is_current {
                    crate::services::OmoService::write_provider_config_to_file(&provider, variant)?;
                }
                if let Err(err) = state.db.save_provider(app_type.as_str(), &provider) {
                    if is_current {
                        if let Err(rollback_err) =
                            crate::services::OmoService::write_config_to_file(state, variant)
                        {
                            log::warn!(
                                "Failed to roll back {} config after DB save error: {}",
                                variant.label,
                                rollback_err
                            );
                        }
                    }
                    return Err(err);
                }
                return Ok(true);
            }
            let live_config_managed = Self::check_live_config_exists(
                &app_type,
                &provider.id,
                Self::provider_live_config_managed(&provider).or_else(|| {
                    existing_provider
                        .as_ref()
                        .and_then(Self::provider_live_config_managed)
                }),
            )?;
            Self::set_provider_live_config_managed(&mut provider, live_config_managed);

            // Save to database after live-config presence is resolved so parse errors
            // do not report failure after already mutating DB state.
            state.db.save_provider(app_type.as_str(), &provider)?;

            if !live_config_managed {
                return Ok(true);
            }
            write_live_with_common_config(state.db.as_ref(), &app_type, &provider)?;
            return Ok(true);
        }

        // Save to database
        state.db.save_provider(app_type.as_str(), &provider)?;

        // For other apps: Check if this is current provider (use effective current, not just DB)
        let effective_current =
            crate::settings::get_effective_current_provider(&state.db, &app_type)?;
        let is_current = effective_current.as_deref() == Some(provider.id.as_str());

        if is_current {
            // 如果 Claude 代理接管处于激活状态，并且代理服务正在运行：
            // - 不直接走普通 Live 写入逻辑
            // - 改为更新 Live 备份，并在 Claude 下同步代理安全的 Live 配置
            let has_live_backup = has_live_backup(state, &app_type);
            let live_taken_over = state
                .proxy_service
                .detect_takeover_in_live_config_for_app(&app_type);
            // Backup or live placeholders mean the live file is currently owned
            // by proxy takeover, including the short activation window before
            // proxy_config.enabled is committed.
            let should_sync_via_proxy = has_live_backup || live_taken_over;

            if should_sync_via_proxy {
                if matches!(app_type, AppType::ClaudeDesktop) {
                    write_live_with_common_config(state.db.as_ref(), &app_type, &provider)?;
                } else {
                    futures::executor::block_on(
                        state
                            .proxy_service
                            .update_live_backup_from_provider(app_type.as_str(), &provider),
                    )
                    .map_err(|e| AppError::Message(format!("更新 Live 备份失败: {e}")))?;
                }

                if futures::executor::block_on(state.proxy_service.is_running()) {
                    if matches!(app_type, AppType::Claude) {
                        futures::executor::block_on(
                            state
                                .proxy_service
                                .sync_claude_live_from_provider_while_proxy_active(&provider),
                        )
                        .map_err(|e| {
                            AppError::Message(format!("同步 Claude Live 配置失败: {e}"))
                        })?;
                    } else if live_taken_over && matches!(app_type, AppType::Codex) {
                        // Codex model mappings are projected into a generated
                        // model_catalog_json file. Refresh takeover-owned Live
                        // immediately so adding/removing mappings cannot leave
                        // the previous catalog pointer and capabilities active.
                        futures::executor::block_on(
                            state
                                .proxy_service
                                .sync_codex_live_from_provider_while_proxy_active(&provider),
                        )
                        .map_err(|e| AppError::Message(format!("同步 Codex Live 配置失败: {e}")))?;
                    }
                }
            } else {
                // CCS-1016: the rewrite is serialized with switches and
                // recorded in the history (source `Edit`).
                let _switch_guard = lock_switch_blocking(state, &app_type);
                let rewrite = LiveRewrite::begin(state, app_type.clone());
                // CCS-410: editing the live provider keeps the user-owned keys
                // the client app added on top of what the old version wrote.
                let written = write_live_preserving_user_keys(
                    state.db.as_ref(),
                    &app_type,
                    &provider,
                    existing_provider.as_ref(),
                );
                if let Err(err) = written {
                    rewrite.finish(
                        state,
                        &SwitchContext::new(crate::services::switch_history::SwitchSource::Edit),
                    );
                    return Err(err);
                }
                // 重写 live 后只重投影本应用的 MCP：全量 sync_all_enabled 会把
                // 无关应用的 live 损坏（如 ~/.claude.json 坏 JSON）牵连进保存
                // 流程。走到这里 DB 与 live 都已按新配置落盘，保存事实上已
                // 成功；投影失败降级为警告，避免制造"保存失败"假象（MCP
                // 投影可自愈：下次切换 / 任一 MCP 启停都会重新投影）。
                if let Err(err) = McpService::sync_enabled_for_app(state, &app_type) {
                    log::warn!(
                        "保存供应商后重投影 {app_type:?} MCP 失败（将在下次同步时自愈）: {err}"
                    );
                }
                rewrite.finish(
                    state,
                    &SwitchContext::new(crate::services::switch_history::SwitchSource::Edit),
                );
            }
        }

        // CCS-1020: project-local bindings of this provider get the new
        // values too.
        crate::services::project_providers::refresh_bindings_for_provider(&app_type, &provider);

        Ok(true)
    }

    /// Delete a provider
    ///
    /// 同时检查本地 settings 和数据库的当前供应商，防止删除任一端正在使用的供应商。
    /// 对于累加模式应用（OpenCode, OpenClaw），可以随时删除任意供应商，同时从 live 配置中移除。
    pub fn delete(state: &AppState, app_type: AppType, id: &str) -> Result<(), AppError> {
        // Additive mode apps - no current provider concept
        if app_type.is_additive_mode() {
            // Single DB read shared across all additive-mode sub-paths below.
            let existing = state.db.get_provider_by_id(id, app_type.as_str())?;

            if matches!(app_type, AppType::OpenCode) {
                let provider_category = existing.as_ref().and_then(|p| p.category.clone());
                let omo_variant = match provider_category.as_deref() {
                    Some("omo") => Some(&crate::services::omo::STANDARD),
                    Some("omo-slim") => Some(&crate::services::omo::SLIM),
                    _ => None,
                };
                if let Some(variant) = omo_variant {
                    let was_current = state.db.is_omo_provider_current(
                        app_type.as_str(),
                        id,
                        variant.category,
                    )?;
                    state.db.delete_provider(app_type.as_str(), id)?;
                    if was_current {
                        crate::services::OmoService::delete_config_file(variant)?;
                    }
                    return Ok(());
                }
            }

            // Non-OMO path for both OpenCode and OpenClaw:
            // remove from live first (atomicity), then DB.
            //
            // Use check_live_config_exists rather than trusting the flag alone: the flag
            // can be stale (Some(false) for a provider that was written to live before the
            // live_config_managed flip was introduced). check_live_config_exists reads the
            // actual file when the flag is Some(false), so it handles historical data correctly.
            let live_managed = existing
                .as_ref()
                .and_then(Self::provider_live_config_managed);
            if Self::check_live_config_exists(&app_type, id, live_managed)? {
                adapters::adapter_for(&app_type).remove_from_live(id)?;
            }
            state.db.delete_provider(app_type.as_str(), id)?;
            return Ok(());
        }

        // For other apps: Check both local settings and database
        let local_current = crate::settings::get_current_provider(&app_type);
        let db_current = state.db.get_current_provider(app_type.as_str())?;

        if local_current.as_deref() == Some(id) || db_current.as_deref() == Some(id) {
            return Err(AppError::Message(
                "无法删除当前正在使用的供应商".to_string(),
            ));
        }

        state.db.delete_provider(app_type.as_str(), id)?;
        // CCS-1020: bindings of a deleted provider are removed (with the
        // keys they wrote into the projects) instead of failing every new
        // session in an auto-switch directory.
        crate::services::project_providers::remove_bindings_for_provider(&app_type, id);
        Ok(())
    }

    /// Remove provider from live config only (for additive mode apps like OpenCode, OpenClaw)
    ///
    /// Does NOT delete from database - provider remains in the list.
    /// This is used when user wants to "remove" a provider from active config
    /// but keep it available for future use.
    pub fn remove_from_live_config(
        state: &AppState,
        app_type: AppType,
        id: &str,
    ) -> Result<(), AppError> {
        match app_type {
            AppType::OpenCode => {
                let provider_category = state
                    .db
                    .get_provider_by_id(id, app_type.as_str())?
                    .and_then(|p| p.category);

                let omo_variant = match provider_category.as_deref() {
                    Some("omo") => Some(&crate::services::omo::STANDARD),
                    Some("omo-slim") => Some(&crate::services::omo::SLIM),
                    _ => None,
                };
                if let Some(variant) = omo_variant {
                    state
                        .db
                        .clear_omo_provider_current(app_type.as_str(), id, variant.category)?;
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
                    adapters::adapter_for(&app_type).remove_from_live(id)?;
                }
            }
            AppType::OpenClaw | AppType::Hermes => {
                adapters::adapter_for(&app_type).remove_from_live(id)?;
            }
            _ => {
                return Err(AppError::Message(format!(
                    "App {} does not support remove from live config",
                    app_type.as_str()
                )));
            }
        }

        if let Some(mut provider) = state.db.get_provider_by_id(id, app_type.as_str())? {
            Self::set_provider_live_config_managed(&mut provider, false);
            state.db.save_provider(app_type.as_str(), &provider)?;
        }

        Ok(())
    }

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
    pub fn switch(state: &AppState, app_type: AppType, id: &str) -> Result<SwitchResult, AppError> {
        let outcome = Self::switch_with(
            state,
            app_type,
            id,
            &SwitchContext::new(crate::services::switch_history::SwitchSource::Manual),
        )?;
        Ok(SwitchResult {
            warnings: outcome.warnings,
            history_entry_id: outcome.entry.map(|e| e.id),
        })
    }

    /// The switch pipeline every entry point goes through (CCS-1201): the
    /// switch and its history entry under the per-app switch lock, then the
    /// post-switch hook ([`post_switch::after_switch`]).
    pub fn switch_with(
        state: &AppState,
        app_type: AppType,
        id: &str,
        ctx: &SwitchContext,
    ) -> Result<SwitchOutcome, AppError> {
        let outcome = {
            // Provider switches and takeover toggles both mutate live config
            // and the restore backup. Serialize every switch per app
            // (CCS-524: all apps, not only the takeover-capable ones), and
            // read providers / current state only once the lock is held so a
            // concurrent switch cannot hand us a stale snapshot (backfill of
            // the wrong provider, lost live writes).
            let _switch_guard = lock_switch_blocking(state, &app_type);
            Self::switch_locked(state, app_type, id, ctx)?
        };
        post_switch::after_switch(state, &outcome);
        Ok(outcome)
    }

    /// [`Self::switch_with`] for a caller that holds the app's switch lock;
    /// the caller runs the post-switch hook.
    pub(crate) fn switch_locked(
        state: &AppState,
        app_type: AppType,
        id: &str,
        ctx: &SwitchContext,
    ) -> Result<SwitchOutcome, AppError> {
        // Check if provider exists
        let providers = state.db.get_all_providers(app_type.as_str())?;
        let _provider = providers
            .get(id)
            .ok_or_else(|| AppError::Message(format!("供应商 {id} 不存在")))?;

        // CCS-715/1016: the provider and live files before the switch, for
        // the history.
        let from_id = crate::settings::get_effective_current_provider(&state.db, &app_type)?;
        let history_paths = crate::services::switch_history::tracked_paths(&app_type);
        let files_before = crate::services::switch_history::FilesState::capture(&history_paths);

        // OMO / OMO Slim and Claude Desktop always take the normal path;
        // otherwise the locked current state decides: backup or live
        // placeholders mean the live file is owned by proxy takeover, even if
        // the proxy server is temporarily stopped or is in the activation
        // window before enabled=true is committed. Shared with the switch
        // preview (CCS-716).
        let has_live_backup = has_live_backup(state, &app_type);
        let should_hot_switch = Self::uses_hot_switch(state, &app_type, _provider, has_live_backup);

        // Block switching to official providers when proxy takeover is active.
        // Using a proxy with official APIs (Anthropic/OpenAI/Google) may cause account bans.
        if should_hot_switch
            && _provider.category.as_deref() == Some("official")
            && !official_provider_supports_proxy_takeover(&app_type, _provider)
        {
            return Err(AppError::localized(
                "switch.official_blocked_by_proxy",
                "代理接管模式下不能切换到官方供应商，使用代理访问官方 API 可能导致账号被封禁。请先关闭代理接管，或选择第三方供应商。",
                "Cannot switch to official provider while proxy takeover is active. Using proxy with official APIs may cause account bans.",
            ));
        }

        let warnings = if should_hot_switch {
            // Proxy takeover mode: hot-switch without restoring upstream Live config.
            // The proxy layer may still refresh proxy-safe Live fields so client labels
            // follow the selected provider while endpoints remain local.
            log::info!(
                "代理接管模式：热切换 {} 的目标供应商为 {}",
                app_type.as_str(),
                id
            );

            futures::executor::block_on(
                state
                    .proxy_service
                    .hot_switch_provider_inner(app_type.as_str(), id),
            )
            .map_err(|e| AppError::Message(format!("热切换失败: {e}")))?;

            // The proxy server will route requests to the new provider via is_current.
            // MCP sync is intentionally skipped while Live config is owned by takeover.
            Vec::new()
        } else {
            // Normal mode: full switch with Live config write
            Self::switch_normal(state, app_type.clone(), id, &providers)?.warnings
        };

        let kind = if ctx.source == crate::services::switch_history::SwitchSource::Revert {
            crate::services::switch_history::SwitchHistoryKind::Revert
        } else {
            crate::services::switch_history::SwitchHistoryKind::Switch
        };
        let entry = crate::services::switch_history::record_change(
            state,
            &app_type,
            kind,
            ctx,
            from_id.as_deref(),
            Some(id),
            &files_before,
            &crate::services::switch_history::FilesState::capture(&history_paths),
        );
        Ok(SwitchOutcome {
            app: app_type,
            from_id,
            to_id: Some(id.to_string()),
            source: ctx.source,
            hot: should_hot_switch,
            warnings,
            entry,
        })
    }

    /// Normal switch flow (non-proxy mode)
    fn switch_normal(
        state: &AppState,
        app_type: AppType,
        id: &str,
        providers: &indexmap::IndexMap<String, Provider>,
    ) -> Result<SwitchResult, AppError> {
        let provider = providers
            .get(id)
            .ok_or_else(|| AppError::Message(format!("供应商 {id} 不存在")))?;

        // OMO ↔ OMO Slim are mutually exclusive; activating one removes the other's config file.
        if matches!(app_type, AppType::OpenCode) {
            let omo_pair = match provider.category.as_deref() {
                Some("omo") => Some((&crate::services::omo::STANDARD, &crate::services::omo::SLIM)),
                Some("omo-slim") => {
                    Some((&crate::services::omo::SLIM, &crate::services::omo::STANDARD))
                }
                _ => None,
            };
            if let Some((enable, disable)) = omo_pair {
                state
                    .db
                    .set_omo_provider_current(app_type.as_str(), id, enable.category)?;
                crate::services::OmoService::write_config_to_file(state, enable)?;
                let mut result = SwitchResult::default();
                if let Err(e) = crate::services::OmoService::delete_config_file(disable) {
                    log::warn!("Failed to remove the inactive OMO config file: {e}");
                    result
                        .warnings
                        .push(format!("omo_config_remove_failed:{}", disable.category));
                }
                return Ok(result);
            }
        }

        let mut result = SwitchResult::default();

        // Backfill: Backfill current live config to current provider
        // Use effective current provider (validated existence) to ensure backfill targets valid provider
        let current_id = crate::settings::get_effective_current_provider(&state.db, &app_type)?;

        // CCS-410: user-owned keys the client app (or the user) added to the
        // live file on their own — plugins, permissions, hooks, Codex project
        // trust — are carried over to the incoming provider. "Added on their
        // own" = not part of what cc-switch last wrote for the outgoing
        // provider; computed before the common-config snippet is re-synced.
        let user_additions = live_user_key_additions(
            state.db.as_ref(),
            &app_type,
            current_id.as_deref().and_then(|cid| providers.get(cid)),
        );

        if let Some(current_id) = current_id.as_deref() {
            if current_id != id {
                Self::backfill_outgoing(state, &app_type, providers, current_id, &mut result);
            }
        }

        // Additive mode apps skip setting is_current (no such concept)
        let previous_pointers = if !app_type.is_additive_mode() {
            let previous_local = crate::settings::get_current_provider(&app_type);
            let previous_db = state
                .db
                .get_current_provider(app_type.as_str())
                .ok()
                .flatten();

            // Update local settings (device-level, takes priority)
            crate::settings::set_current_provider(&app_type, Some(id))?;

            // Update database is_current (as default for new devices)
            if let Err(e) = state.db.set_current_provider(app_type.as_str(), id) {
                let _ = crate::settings::set_current_provider(&app_type, previous_local.as_deref());
                return Err(e);
            }
            Some((previous_local, previous_db))
        } else {
            None
        };

        // Sync to live (write_gemini_live handles security flag internally for Gemini)
        //
        // If the live write fails, roll the "current provider" pointers back so the UI
        // doesn't show a provider the CLI isn't actually using.
        if let Err(e) = write_live_with_common_config_and_user_keys(
            state.db.as_ref(),
            &app_type,
            provider,
            user_additions.as_ref(),
            &mut result.warnings,
        ) {
            if let Some((previous_local, previous_db)) = previous_pointers {
                if let Err(re) =
                    crate::settings::set_current_provider(&app_type, previous_local.as_deref())
                {
                    log::error!("Rollback of local current provider failed: {re}");
                }
                let db_rollback = match previous_db {
                    Some(previous_db) => state
                        .db
                        .set_current_provider(app_type.as_str(), &previous_db),
                    None => state.db.clear_current_provider(app_type.as_str()),
                };
                if let Err(re) = db_rollback {
                    log::error!("Rollback of database current provider failed: {re}");
                }
            }
            return Err(e);
        }

        // Hermes is additive, so "switching" doesn't overwrite a live config file
        // — we instead update the top-level `model:` section to point at this
        // provider's first declared model. Without this, clicking "switch" would
        // only shuffle entries in custom_providers[] while Hermes keeps using
        // whatever `model.provider` was set before.
        if matches!(app_type, AppType::Hermes) {
            if let Err(e) =
                crate::hermes_config::apply_switch_defaults(&provider.id, &provider.settings_config)
            {
                log::warn!(
                    "Failed to update Hermes model defaults after switching to '{}': {e}",
                    provider.id
                );
                result
                    .warnings
                    .push(format!("hermes_model_defaults_failed:{}", provider.id));
            }
        }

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
                    adapters::adapter_for(&app_type).remove_from_live(&provider.id);

                match rollback_result {
                    Ok(()) => {
                        return Err(AppError::Message(format!(
                            "Failed to persist live_config_managed for '{}' after writing live config; live changes were rolled back: {e}",
                            provider.id
                        )));
                    }
                    Err(rollback_err) => {
                        return Err(AppError::Message(format!(
                            "Failed to persist live_config_managed for '{}' after writing live config: {e}; additionally failed to roll back live config: {rollback_err}",
                            provider.id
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
        if let Err(err) = McpService::sync_enabled_for_app(state, &app_type) {
            log::warn!("切换供应商后重投影 {app_type:?} MCP 失败（将在下次同步时自愈）: {err}");
        }

        Ok(result)
    }

    /// Backfill (before switching away): the outgoing provider takes over
    /// the live edits made since it was written (provider-owned keys only,
    /// CCS-410), after shareable changes went into the common-config
    /// snippet. Additive apps keep every provider in one file: no backfill.
    pub(crate) fn backfill_outgoing(
        state: &AppState,
        app_type: &AppType,
        providers: &indexmap::IndexMap<String, Provider>,
        current_id: &str,
        result: &mut SwitchResult,
    ) {
        if app_type.is_additive_mode() {
            return;
        }
        let Ok(live_config) = read_live_settings(app_type.clone()) else {
            return;
        };
        let Some(mut current_provider) = providers.get(current_id).cloned() else {
            return;
        };
        // Before switching away, shareable live changes (plugins, hooks or
        // preferences the user added in the app) go into the common-config
        // snippet, then the rest is stripped and backfilled; see
        // sync_common_config_snippet_from_live.
        Self::sync_common_config_snippet_from_live(
            state,
            app_type,
            &current_provider,
            &live_config,
            result,
        );

        // Only provider-owned keys (and keys the provider already declares)
        // are backfilled (CCS-410).
        let live_for_backfill =
            ownership::restrict_backfill(app_type, live_config, &current_provider.settings_config);
        current_provider.settings_config = strip_common_config_from_live_settings(
            state.db.as_ref(),
            app_type,
            &current_provider,
            live_for_backfill,
        );
        if let Err(e) = state.db.save_provider(app_type.as_str(), &current_provider) {
            log::warn!("Backfill failed: {e}");
            result
                .warnings
                .push(format!("backfill_failed:{current_id}"));
        }
    }

    /// Writes the current providers of every app to their live files after
    /// a sync download, restore or import (source `SyncApply`).
    pub fn sync_current_to_live(state: &AppState) -> Result<(), AppError> {
        Self::sync_current_to_live_with(
            state,
            &SwitchContext::new(crate::services::switch_history::SwitchSource::SyncApply),
        )
    }

    /// [`Self::sync_current_to_live`] with an explicit source. Holds every
    /// app's switch lock, so the rewrite cannot interleave with a tray or
    /// auto-switch write (CCS-1017).
    pub fn sync_current_to_live_with(
        state: &AppState,
        ctx: &SwitchContext,
    ) -> Result<(), AppError> {
        let apps: Vec<AppType> = AppType::all().collect();
        let _guards = lock_switches_blocking(state, &apps);
        Self::sync_current_to_live_locked(state, ctx)
    }

    /// [`Self::sync_current_to_live_with`] for a caller holding every app's
    /// switch lock. Each app whose live files changed gets a history entry
    /// (one group) and the post-switch hook.
    pub(crate) fn sync_current_to_live_locked(
        state: &AppState,
        ctx: &SwitchContext,
    ) -> Result<(), AppError> {
        let group = ctx
            .group_id
            .clone()
            .unwrap_or_else(post_switch::new_group_id);
        let ctx = SwitchContext {
            source: ctx.source,
            group_id: Some(group),
        };
        let before: Vec<_> = AppType::all()
            .map(|app| LiveRewrite::begin(state, app))
            .collect();
        let result = live::sync_current_to_live_locked(state);
        for rewrite in before {
            rewrite.finish(state, &ctx);
        }
        result
    }

    /// Re-writes the current provider of `app_type` to its live files after
    /// it was edited (source `Edit`).
    pub fn sync_current_provider_for_app(
        state: &AppState,
        app_type: AppType,
    ) -> Result<(), AppError> {
        Self::sync_current_provider_for_app_with(
            state,
            app_type,
            &SwitchContext::new(crate::services::switch_history::SwitchSource::Edit),
        )
    }

    /// [`Self::sync_current_provider_for_app`] with an explicit source
    /// (`Import` after a team-bundle import). The live rewrite happens under
    /// the app's switch lock and is recorded in the history (CCS-1016).
    pub fn sync_current_provider_for_app_with(
        state: &AppState,
        app_type: AppType,
        ctx: &SwitchContext,
    ) -> Result<(), AppError> {
        let guard = lock_switch_blocking(state, &app_type);
        if app_type.is_additive_mode() {
            let rewrite = LiveRewrite::begin(state, app_type.clone());
            let result = sync_current_provider_for_app_to_live(state, &app_type);
            rewrite.finish(state, ctx);
            return result;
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

        let has_live_backup = has_live_backup(state, &app_type);

        let live_taken_over = state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app_type);

        // See the save path above: backup/placeholders are the ownership signal
        // here, not just proxy_config.enabled.
        if has_live_backup || live_taken_over {
            if matches!(app_type, AppType::ClaudeDesktop) {
                let rewrite = LiveRewrite::begin(state, app_type.clone());
                let result = write_live_with_common_config(state.db.as_ref(), &app_type, provider);
                rewrite.finish(state, ctx);
                return result;
            }

            // The live files belong to the proxy: only its restore backup
            // changes (it takes the switch lock itself).
            drop(guard);
            futures::executor::block_on(
                state
                    .proxy_service
                    .update_live_backup_from_provider(app_type.as_str(), provider),
            )
            .map_err(|e| AppError::Message(format!("更新 Live 备份失败: {e}")))?;
            return Ok(());
        }

        let rewrite = LiveRewrite::begin(state, app_type.clone());
        let result = sync_current_provider_for_app_to_live(state, &app_type);
        rewrite.finish(state, ctx);
        result
    }

    pub fn migrate_legacy_common_config_usage(
        state: &AppState,
        app_type: AppType,
        legacy_snippet: &str,
    ) -> Result<(), AppError> {
        if app_type.is_additive_mode() || legacy_snippet.trim().is_empty() {
            return Ok(());
        }

        let providers = state.db.get_all_providers(app_type.as_str())?;

        for provider in providers.values() {
            if provider
                .meta
                .as_ref()
                .and_then(|meta| meta.common_config_enabled)
                .is_some()
            {
                continue;
            }

            if !live::provider_uses_common_config(&app_type, provider, Some(legacy_snippet)) {
                continue;
            }

            let mut updated_provider = provider.clone();
            updated_provider
                .meta
                .get_or_insert_with(Default::default)
                .common_config_enabled = Some(true);

            match live::remove_common_config_from_settings(
                &app_type,
                &updated_provider.settings_config,
                legacy_snippet,
            ) {
                Ok(settings) => updated_provider.settings_config = settings,
                Err(err) => {
                    log::warn!(
                        "Failed to normalize legacy common config for {} provider '{}': {err}",
                        app_type.as_str(),
                        updated_provider.id
                    );
                }
            }

            state
                .db
                .save_provider(app_type.as_str(), &updated_provider)?;
        }

        Ok(())
    }

    pub fn migrate_legacy_common_config_usage_if_needed(
        state: &AppState,
        app_type: AppType,
    ) -> Result<(), AppError> {
        if app_type.is_additive_mode() {
            return Ok(());
        }

        let Some(snippet) = state.db.get_config_snippet(app_type.as_str())? else {
            return Ok(());
        };

        if snippet.trim().is_empty() {
            return Ok(());
        }

        Self::migrate_legacy_common_config_usage(state, app_type, &snippet)
    }

    /// Import default configuration from live files (re-export)
    ///
    /// Returns `Ok(true)` if imported, `Ok(false)` if skipped.
    pub fn import_default_config(state: &AppState, app_type: AppType) -> Result<bool, AppError> {
        import_default_config(state, app_type)
    }

    pub fn should_import_default_config_on_startup(
        state: &AppState,
        app_type: &AppType,
    ) -> Result<bool, AppError> {
        should_import_default_config_on_startup(state, app_type)
    }

    /// Read current live settings (re-export)
    pub fn read_live_settings(app_type: AppType) -> Result<Value, AppError> {
        read_live_settings(app_type)
    }

    /// Get custom endpoints list (re-export)
    pub fn get_custom_endpoints(
        state: &AppState,
        app_type: AppType,
        provider_id: &str,
    ) -> Result<Vec<CustomEndpoint>, AppError> {
        endpoints::get_custom_endpoints(state, app_type, provider_id)
    }

    /// Add custom endpoint (re-export)
    pub fn add_custom_endpoint(
        state: &AppState,
        app_type: AppType,
        provider_id: &str,
        url: String,
    ) -> Result<(), AppError> {
        endpoints::add_custom_endpoint(state, app_type, provider_id, url)
    }

    /// Remove custom endpoint (re-export)
    pub fn remove_custom_endpoint(
        state: &AppState,
        app_type: AppType,
        provider_id: &str,
        url: String,
    ) -> Result<(), AppError> {
        endpoints::remove_custom_endpoint(state, app_type, provider_id, url)
    }

    /// Update endpoint last used timestamp (re-export)
    pub fn update_endpoint_last_used(
        state: &AppState,
        app_type: AppType,
        provider_id: &str,
        url: String,
    ) -> Result<(), AppError> {
        endpoints::update_endpoint_last_used(state, app_type, provider_id, url)
    }

    /// Update provider sort order
    pub fn update_sort_order(
        state: &AppState,
        app_type: AppType,
        updates: Vec<ProviderSortUpdate>,
    ) -> Result<bool, AppError> {
        let mut providers = state.db.get_all_providers(app_type.as_str())?;

        for update in updates {
            if let Some(provider) = providers.get_mut(&update.id) {
                provider.sort_index = Some(update.sort_index);
                state.db.save_provider(app_type.as_str(), provider)?;
            }
        }

        Ok(true)
    }

    /// Query provider usage (re-export)
    pub async fn query_usage(
        state: &AppState,
        app_type: AppType,
        provider_id: &str,
    ) -> Result<UsageResult, AppError> {
        usage::query_usage(state, app_type, provider_id).await
    }

    /// Test usage script (re-export)
    #[allow(clippy::too_many_arguments)]
    pub async fn test_usage_script(
        state: &AppState,
        app_type: AppType,
        provider_id: &str,
        script_code: &str,
        timeout: u64,
        api_key: Option<&str>,
        base_url: Option<&str>,
        access_token: Option<&str>,
        user_id: Option<&str>,
        template_type: Option<&str>,
    ) -> Result<UsageResult, AppError> {
        usage::test_usage_script(
            state,
            app_type,
            provider_id,
            script_code,
            timeout,
            api_key,
            base_url,
            access_token,
            user_id,
            template_type,
        )
        .await
    }

    pub(crate) fn write_gemini_live(provider: &Provider) -> Result<(), AppError> {
        write_gemini_live(provider)
    }
}

/// Normalize Claude model keys in a JSON value
///
/// Reads old key (ANTHROPIC_SMALL_FAST_MODEL), writes new keys (DEFAULT_*), and deletes old key.
pub(crate) fn normalize_claude_models_in_value(settings: &mut Value) -> bool {
    let mut changed = false;
    let env = match settings.get_mut("env").and_then(|v| v.as_object_mut()) {
        Some(obj) => obj,
        None => return changed,
    };

    let model = env
        .get("ANTHROPIC_MODEL")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let small_fast = env
        .get("ANTHROPIC_SMALL_FAST_MODEL")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let current_haiku = env
        .get("ANTHROPIC_DEFAULT_HAIKU_MODEL")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let current_sonnet = env
        .get("ANTHROPIC_DEFAULT_SONNET_MODEL")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let current_opus = env
        .get("ANTHROPIC_DEFAULT_OPUS_MODEL")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let target_haiku = current_haiku
        .or_else(|| small_fast.clone())
        .or_else(|| model.clone());
    let target_sonnet = current_sonnet
        .or_else(|| model.clone())
        .or_else(|| small_fast.clone());
    let target_opus = current_opus
        .or_else(|| model.clone())
        .or_else(|| small_fast.clone());

    if env.get("ANTHROPIC_DEFAULT_HAIKU_MODEL").is_none() {
        if let Some(v) = target_haiku {
            env.insert(
                "ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(),
                Value::String(v),
            );
            changed = true;
        }
    }
    if env.get("ANTHROPIC_DEFAULT_SONNET_MODEL").is_none() {
        if let Some(v) = target_sonnet {
            env.insert(
                "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
                Value::String(v),
            );
            changed = true;
        }
    }
    if env.get("ANTHROPIC_DEFAULT_OPUS_MODEL").is_none() {
        if let Some(v) = target_opus {
            env.insert("ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(), Value::String(v));
            changed = true;
        }
    }

    if env.remove("ANTHROPIC_SMALL_FAST_MODEL").is_some() {
        changed = true;
    }

    changed
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub struct ProviderSortUpdate {
    pub id: String,
    #[serde(rename = "sortIndex")]
    pub sort_index: usize,
}

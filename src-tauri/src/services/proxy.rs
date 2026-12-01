//! 代理服务业务逻辑层
//!
//! 提供代理服务器的启动、停止和配置管理

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::server::ProxyServer;
use crate::proxy::switch_lock::SwitchLockManager;
use crate::proxy::types::*;
use crate::services::provider::{
    build_effective_settings_with_common_config, write_live_with_common_config,
};
use serde_json::{json, Map, Value};
use std::str::FromStr;
use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::RwLock;

/// 用于接管 Live 配置时的占位符（避免客户端提示缺少 key，同时不泄露真实 Token）
const PROXY_TOKEN_PLACEHOLDER: &str = "PROXY_MANAGED";

/// 代理接管模式下需要从 Claude Live 配置中移除的"模型覆盖"字段。
///
/// 原因：接管模式下 `*_MODEL` 必须由 CC Switch 写成稳定的 Claude 角色别名，
/// 再由本地代理映射到当前供应商真实模型；`*_MODEL_NAME` 也需要同步接管，
/// 否则 Claude Code 模型菜单会残留上一个供应商的显示名称。
const CLAUDE_MODEL_OVERRIDE_ENV_KEYS: [&str; 12] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_REASONING_MODEL", // legacy: 已废弃，但旧配置可能残留
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "ANTHROPIC_SMALL_FAST_MODEL", // Legacy key (已废弃)：历史版本使用该字段区分 small/fast 模型
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

const CLAUDE_TAKEOVER_HAIKU_MODEL: &str = "claude-haiku-4-5";
const CLAUDE_TAKEOVER_SONNET_MODEL: &str = "claude-sonnet-4-6";
const CLAUDE_TAKEOVER_OPUS_MODEL: &str = "claude-opus-4-8";
const CLAUDE_TAKEOVER_FABLE_MODEL: &str = "claude-fable-5";
// 写给 Claude Code 时沿用文档示例的大写形式；解析侧大小写不敏感。
const CLAUDE_ONE_M_MARKER_FOR_CLIENT: &str = "[1M]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClaudeTakeoverAuthPolicy {
    PreserveExistingOrAuthToken,
    ManagedAccount { keep_auth_token: bool },
}

#[derive(Clone)]
pub struct ProxyService {
    db: Arc<Database>,
    server: Arc<RwLock<Option<ProxyServer>>>,
    /// AppHandle，用于传递给 ProxyServer 以支持故障转移时的 UI 更新
    app_handle: Arc<std::sync::RwLock<Option<tauri::AppHandle>>>,
    switch_locks: SwitchLockManager,
    /// Serializes start / stop / restart so concurrent calls cannot create two
    /// servers or interleave a restart with a stop (PRX-06).
    lifecycle: Arc<tokio::sync::Mutex<()>>,
    /// Breakers / history that survive server restarts (PRX-07).
    shared_state: crate::proxy::server::ProxySharedState,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HotSwitchOutcome {
    pub logical_target_changed: bool,
}

impl ProxyService {
    pub fn new(db: Arc<Database>) -> Self {
        let shared_state = crate::proxy::server::ProxySharedState::new(db.clone());
        Self {
            db,
            server: Arc::new(RwLock::new(None)),
            app_handle: Arc::new(std::sync::RwLock::new(None)),
            switch_locks: SwitchLockManager::new(),
            lifecycle: Arc::new(tokio::sync::Mutex::new(())),
            shared_state,
        }
    }

    fn get_current_provider_for_app(&self, app_type: &AppType) -> Result<Option<Provider>, String> {
        let Some(current_id) = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| format!("获取 {app_type:?} 当前供应商失败: {e}"))?
        else {
            return Ok(None);
        };

        self.db
            .get_provider_by_id(&current_id, app_type.as_str())
            .map_err(|e| format!("读取 {app_type:?} 当前供应商失败: {e}"))
    }

    async fn refresh_active_target_from_current_provider(&self, app_type: &AppType) {
        let Ok(Some(provider)) = self.get_current_provider_for_app(app_type) else {
            return;
        };
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .set_active_target(app_type.as_str(), &provider.id, &provider.name)
                .await;
        }
    }

    async fn rollback_hot_switch_preparation(
        &self,
        app_type: &AppType,
        previous_backup: Option<&LiveBackup>,
        previous_provider_id: Option<&str>,
        should_sync_backup: bool,
        live_taken_over: bool,
        previous_live_before_direct_write: Option<&Value>,
    ) {
        if !should_sync_backup {
            return;
        }

        let rollback_result = match previous_backup {
            Some(backup) => {
                self.db
                    .save_live_backup(app_type.as_str(), &backup.original_config)
                    .await
            }
            None => self.db.delete_live_backup(app_type.as_str()).await,
        };
        if let Err(error) = rollback_result {
            log::error!("{} 热切换失败后恢复原备份失败: {error}", app_type.as_str());
        }

        if let Some(previous_live) = previous_live_before_direct_write {
            if let Err(error) = self.write_codex_live_verbatim(previous_live) {
                log::error!(
                    "{} 热切换失败后恢复直接写入前的 Live 配置失败: {error}",
                    app_type.as_str()
                );
            }
            return;
        }

        let Some(previous_provider_id) = previous_provider_id else {
            return;
        };
        let Ok(Some(previous_provider)) = self
            .db
            .get_provider_by_id(previous_provider_id, app_type.as_str())
        else {
            return;
        };

        let live_result = if matches!(app_type, AppType::Claude) {
            self.sync_claude_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else if live_taken_over && matches!(app_type, AppType::Codex) {
            self.sync_codex_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else if live_taken_over && matches!(app_type, AppType::GrokBuild) {
            self.sync_grok_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else {
            Ok(())
        };
        if let Err(error) = live_result {
            log::error!(
                "{} 热切换失败后恢复原 Live 配置失败: {error}",
                app_type.as_str()
            );
        }
    }

    fn require_current_provider_for_app(&self, app_type: &AppType) -> Result<Provider, String> {
        self.get_current_provider_for_app(app_type)?
            .ok_or_else(|| format!("{app_type:?} 当前供应商不存在，无法接管 Live 配置"))
    }

    /// 设置 AppHandle（在应用初始化时调用）
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        *self.app_handle.write().unwrap_or_else(|e| e.into_inner()) = Some(handle);
    }

    fn current_app_handle(&self) -> Option<tauri::AppHandle> {
        self.app_handle
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) async fn lock_switch_for_app(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    /// 获取服务器状态
    pub async fn get_status(&self) -> Result<ProxyStatus, String> {
        if let Some(server) = self.server.read().await.as_ref() {
            Ok(server.get_status().await)
        } else {
            // 服务器未运行时返回默认状态
            Ok(ProxyStatus {
                running: false,
                ..Default::default()
            })
        }
    }

    /// 获取代理配置
    pub async fn get_config(&self) -> Result<ProxyConfig, String> {
        self.db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))
    }

    /// 更新代理配置
    pub async fn update_config(&self, config: &ProxyConfig) -> Result<(), String> {
        // 记录旧配置用于判定是否需要重启
        let previous = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

        // 保存到数据库（保持 live_takeover_active 状态不变）
        let mut new_config = config.clone();
        new_config.live_takeover_active = previous.live_takeover_active;

        self.db
            .update_proxy_config(new_config.clone())
            .await
            .map_err(|e| format!("保存代理配置失败: {e}"))?;

        // 检查服务器当前状态
        let lifecycle = self.lifecycle.lock().await;
        if self.server.read().await.is_none() {
            return Ok(());
        }

        // 判断是否需要重启（地址或端口变更）
        let require_restart = new_config.listen_address != previous.listen_address
            || new_config.listen_port != previous.listen_port;

        if require_restart {
            // Stop the old server without holding the server lock across the
            // (up to 5s) shutdown, so status queries are not blocked.
            let old_server = self.server.write().await.take();
            if let Some(server) = old_server {
                if let Err(e) = server.stop().await {
                    *self.server.write().await = Some(server);
                    return Err(format!("重启前停止代理服务器失败: {e}"));
                }
            }

            let app_handle = self.current_app_handle();
            let new_server = ProxyServer::with_shared_state(
                new_config.clone(),
                self.db.clone(),
                app_handle.clone(),
                self.shared_state.clone(),
            );
            let started = match new_server.start().await {
                Ok(info) => match self
                    .persist_ephemeral_listen_port_if_needed(&new_config, info.port)
                    .await
                {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        let _ = new_server.stop().await;
                        Err(e)
                    }
                },
                Err(e) => Err(format!("重启代理服务器失败: {e}")),
            };

            if let Err(e) = started {
                // Roll back: bring the proxy back on the previous address so
                // live configs that still point at it keep working.
                let fallback = ProxyServer::with_shared_state(
                    previous.clone(),
                    self.db.clone(),
                    app_handle,
                    self.shared_state.clone(),
                );
                match fallback.start().await {
                    Ok(_) => {
                        *self.server.write().await = Some(fallback);
                        log::warn!("新代理配置启动失败，已恢复到原监听地址: {e}");
                        if let Err(db_err) = self.db.update_proxy_config(previous.clone()).await {
                            log::warn!("回滚代理配置到数据库失败: {db_err}");
                        }
                        return Err(format!("{e}（已恢复到原配置）"));
                    }
                    Err(rollback_err) => {
                        return Err(format!("{e}；恢复原配置也失败: {rollback_err}"));
                    }
                }
            }

            *self.server.write().await = Some(new_server);
            log::info!("代理配置已更新，服务器已自动重启应用最新配置");

            // 如果当前存在任意 app 的 Live 接管，需要同步更新 Live 中的代理地址（否则客户端仍指向旧端口）
            drop(lifecycle);
            if let Ok(takeover) = self.get_takeover_status().await {
                let mut updated_any = false;

                if takeover.claude {
                    self.takeover_live_config_best_effort(&AppType::Claude)
                        .await?;
                    updated_any = true;
                }
                if takeover.codex {
                    self.takeover_live_config_best_effort(&AppType::Codex)
                        .await?;
                    updated_any = true;
                }
                if takeover.gemini {
                    self.takeover_live_config_best_effort(&AppType::Gemini)
                        .await?;
                    updated_any = true;
                }
                if takeover.grokbuild {
                    self.takeover_live_config_best_effort(&AppType::GrokBuild)
                        .await?;
                    updated_any = true;
                }

                if updated_any {
                    log::info!("已同步更新 Live 配置中的代理地址");
                }
            }

            return Ok(());
        } else if let Some(server) = self.server.read().await.as_ref() {
            server.apply_runtime_config(&new_config).await;
            log::info!("代理配置已实时应用，无需重启代理服务器");
        }

        Ok(())
    }

    /// 检查服务器是否正在运行
    pub async fn is_running(&self) -> bool {
        self.server.read().await.is_some()
    }

    /// 热更新熔断器配置
    ///
    /// 如果代理服务器正在运行，将新配置应用到所有已创建的熔断器实例
    pub async fn update_circuit_breaker_configs(
        &self,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), String> {
        if let Some(server) = self.server.read().await.as_ref() {
            server.update_circuit_breaker_configs(config).await;
            log::info!("已热更新运行中的熔断器配置");
        } else {
            log::debug!("代理服务器未运行，熔断器配置将在下次启动时生效");
        }
        Ok(())
    }

    /// 热更新指定应用的熔断器配置
    pub async fn update_circuit_breaker_config_for_app(
        &self,
        app_type: &str,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), String> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .update_circuit_breaker_config_for_app(app_type, config)
                .await;
            log::info!("已热更新 {app_type} 运行中的熔断器配置");
        } else {
            log::debug!("{app_type} 熔断器配置将在下次代理启动时生效");
        }
        Ok(())
    }

    /// 重置指定 Provider 的熔断器
    ///
    /// 如果代理服务器正在运行，立即重置内存中的熔断器状态
    pub async fn reset_provider_circuit_breaker(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<(), String> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .reset_provider_circuit_breaker(provider_id, app_type)
                .await;
            log::info!("已重置 Provider {provider_id} (app: {app_type}) 的熔断器");
        }
        Ok(())
    }

    /// Re-send a captured request to another provider (PX-04). Needs the
    /// proxy to be running; never touches live configs.
    /// The running server's request state (tests build request contexts).
    #[cfg(test)]
    pub(crate) async fn state_for_tests(&self) -> Option<crate::proxy::server::ProxyState> {
        self.server
            .read()
            .await
            .as_ref()
            .map(|server| server.state().clone())
    }

    /// RT-06: which providers would serve a described request, in order,
    /// and why others are skipped. Uses the live breaker state (kept across
    /// proxy restarts) and sends nothing.
    pub async fn simulate_routing(
        &self,
        app_type: &str,
        input: &crate::proxy::route_plan::RoutingSimulationInput,
    ) -> crate::proxy::route_plan::RoutingSimulationResult {
        crate::proxy::route_plan::simulate(
            &self.shared_state.provider_router,
            &self.db,
            app_type,
            input,
        )
        .await
    }

    pub async fn replay_request(
        &self,
        capture_id: &str,
        provider_id: &str,
    ) -> Result<crate::proxy::side_request::ReplayResult, crate::error::AppError> {
        let state = self
            .server
            .read()
            .await
            .as_ref()
            .map(|server| server.state().clone());
        let Some(state) = state else {
            return Err(crate::error::AppError::localized(
                "replay.proxy_not_running",
                "重放需要先启动本地代理",
                "Start the local proxy to replay requests",
            ));
        };
        crate::proxy::side_request::replay(&state, capture_id, provider_id).await
    }

    /// Empty the response cache (PX-09).
    pub fn clear_response_cache(&self) {
        self.shared_state.response_cache.clear();
    }

    /// Drop cached spend-limit verdicts (after a provider's limits change).
    pub fn invalidate_limit_cache(&self) {
        self.shared_state.provider_router.invalidate_limit_cache();
    }

    /// Live breaker statistics, or `None` when the proxy is not running or the
    /// provider has not served a request yet (FEAT-01).
    pub async fn circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<crate::proxy::circuit_breaker::CircuitBreakerStats> {
        let server = self.server.read().await;
        match server.as_ref() {
            Some(server) => server.circuit_breaker_stats(provider_id, app_type).await,
            None => None,
        }
    }
}

mod backup_restore;
mod claude_takeover;
mod detection;
mod hot_switch;
mod lifecycle;
mod live_io;
mod passthrough_takeover;
mod stop;
mod takeover;
#[cfg(test)]
mod tests;

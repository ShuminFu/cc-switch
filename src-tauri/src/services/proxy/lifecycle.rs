//! Proxy server lifecycle: start / stop (with and without takeover),
//! status, configuration and circuit-breaker settings.

use super::*;
use crate::services::proxy::error::{proxy_err, ProxyServiceError};

impl ProxyService {
    /// 启动代理服务器
    pub async fn start(&self) -> Result<ProxyServerInfo, ProxyServiceError> {
        let _lifecycle = self.lifecycle_lock.lock().await;
        self.start_locked().await
    }

    pub(super) async fn start_locked(&self) -> Result<ProxyServerInfo, ProxyServiceError> {
        // 1. 启动时自动设置 proxy_enabled = true
        let mut global_config = crate::commands::run_blocking(|| self.db.get_global_proxy_config())
            .map_err(|e| proxy_err!("proxy.getGlobalConfigFailed", e))?;

        if !global_config.proxy_enabled {
            global_config.proxy_enabled = true;
            crate::commands::run_blocking(|| {
                self.db.update_global_proxy_config(global_config.clone())
            })
            .map_err(|e| proxy_err!("proxy.updateMasterSwitchFailed", e))?;
        }

        // 2. 获取配置
        let config = crate::commands::run_blocking(|| self.db.get_proxy_config())
            .map_err(|e| proxy_err!("proxy.getConfigFailed", e))?;

        // 3. 若已在运行：确保持久化状态（如需要）并返回当前信息
        if let Some(server) = self.server.read().await.as_ref() {
            let status = server.get_status().await;
            return Ok(ProxyServerInfo {
                address: status.address,
                port: status.port,
                // 无法精确取回首次启动时间，返回当前时间用于 UI 展示即可
                started_at: chrono::Utc::now().to_rfc3339(),
            });
        }

        // 4. 创建并启动服务器
        let app_handle = self.app_handle.read().await.clone();
        let server = ProxyServer::new(config.clone(), self.db.clone(), app_handle);
        let info = server
            .start()
            .await
            .map_err(|e| proxy_err!("proxy.startFailed", e))?;
        if let Err(e) = self
            .persist_ephemeral_listen_port_if_needed(&config, info.port)
            .await
        {
            let _ = server.stop().await;
            return Err(e);
        }

        // 5. 保存服务器实例
        *self.server.write().await = Some(server);

        log::info!("代理服务器已启动: {}:{}", info.address, info.port);
        Ok(info)
    }

    pub(super) async fn persist_ephemeral_listen_port_if_needed(
        &self,
        config: &ProxyConfig,
        actual_port: u16,
    ) -> Result<(), ProxyServiceError> {
        if config.listen_port != 0 {
            return Ok(());
        }

        let mut resolved_config = config.clone();
        resolved_config.listen_port = actual_port;
        crate::commands::run_blocking(|| self.db.update_proxy_config(resolved_config))
            .map_err(|e| proxy_err!("proxy.saveDynamicPortFailed", e))
    }

    pub(super) async fn start_before_takeover_if_ephemeral_port(
        &self,
    ) -> Result<bool, ProxyServiceError> {
        let config = crate::commands::run_blocking(|| self.db.get_proxy_config())
            .map_err(|e| proxy_err!("proxy.getConfigFailed", e))?;
        if config.listen_port != 0 || self.is_running().await {
            return Ok(false);
        }

        self.start().await?;
        Ok(true)
    }

    /// 启动代理服务器（带 Live 配置接管）
    pub async fn start_with_takeover(&self) -> Result<ProxyServerInfo, ProxyServiceError> {
        // 1. 备份各应用的 Live 配置
        self.backup_live_configs().await?;

        // 2. 同步 Live 配置中的 Token 到数据库（确保代理能读到最新的 Token）
        if let Err(e) = self.sync_live_to_providers().await {
            // 同步失败时尚未写入接管配置，但备份可能包含敏感信息，尽量清理
            if let Err(clean_err) =
                crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync())
            {
                log::warn!("清理 Live 备份失败: {clean_err}");
            }
            return Err(e);
        }

        // 端口 0 需要先启动代理拿到 OS 分配的真实端口，否则接管 Live 配置会写出 :0。
        let started_proxy_before_takeover =
            match self.start_before_takeover_if_ephemeral_port().await {
                Ok(started) => started,
                Err(e) => {
                    if let Err(clean_err) =
                        crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync())
                    {
                        log::warn!("清理 Live 备份失败: {clean_err}");
                    }
                    return Err(e);
                }
            };

        // 3. 在写入接管配置之前先落盘接管标志：
        //    这样即使在接管过程中断电/kill，下次启动也能检测到并自动恢复。
        if let Err(e) =
            crate::commands::run_blocking(|| self.db.set_live_takeover_active_sync(true))
        {
            if let Err(clean_err) =
                crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync())
            {
                log::warn!("清理 Live 备份失败: {clean_err}");
            }
            if started_proxy_before_takeover {
                let _ = self.stop().await;
            }
            return Err(proxy_err!("proxy.setTakeoverStateFailed", e));
        }

        // 4. 接管各应用的 Live 配置（写入代理地址，清空 Token）
        if let Err(e) = self.takeover_live_configs().await {
            // 接管失败（可能是部分写入），尝试恢复原始配置；若恢复失败则保留标志与备份，等待下次启动自动恢复。
            log::error!("接管 Live 配置失败，尝试恢复原始配置: {e}");
            match self.restore_live_configs().await {
                Ok(()) => {
                    let _ = crate::commands::run_blocking(|| {
                        self.db.set_live_takeover_active_sync(false)
                    });
                    let _ =
                        crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync());
                }
                Err(restore_err) => {
                    log::error!("恢复原始配置失败，将保留备份以便下次启动恢复: {restore_err}");
                }
            }
            if started_proxy_before_takeover {
                let _ = self.stop().await;
            }
            return Err(e);
        }

        // 5. 启动代理服务器
        match self.start().await {
            Ok(info) => Ok(info),
            Err(e) => {
                // 启动失败，恢复原始配置
                log::error!("代理启动失败，尝试恢复原始配置: {e}");
                match self.restore_live_configs().await {
                    Ok(()) => {
                        let _ = crate::commands::run_blocking(|| {
                            self.db.set_live_takeover_active_sync(false)
                        });
                        let _ = crate::commands::run_blocking(|| {
                            self.db.delete_all_live_backups_sync()
                        });
                    }
                    Err(restore_err) => {
                        log::error!("恢复原始配置失败，将保留备份以便下次启动恢复: {restore_err}");
                    }
                }
                if started_proxy_before_takeover {
                    let _ = self.stop().await;
                }
                Err(e)
            }
        }
    }

    /// 停止代理服务器
    pub async fn stop(&self) -> Result<(), ProxyServiceError> {
        let _lifecycle = self.lifecycle_lock.lock().await;
        if let Some(server) = self.server.write().await.take() {
            server
                .stop()
                .await
                .map_err(|e| proxy_err!("proxy.stopFailed", e))?;

            // 停止时设置 proxy_enabled = false
            let mut global_config =
                crate::commands::run_blocking(|| self.db.get_global_proxy_config())
                    .map_err(|e| proxy_err!("proxy.getGlobalConfigFailed", e))?;

            if global_config.proxy_enabled {
                global_config.proxy_enabled = false;
                if let Err(e) = crate::commands::run_blocking(|| {
                    self.db.update_global_proxy_config(global_config)
                }) {
                    log::warn!("更新代理总开关失败: {e}");
                }
            }

            log::info!("代理服务器已停止");
            Ok(())
        } else {
            Err(proxy_err!("proxy.notRunning"))
        }
    }

    /// 停止代理服务器（恢复 Live 配置，用户手动关闭时使用）
    ///
    /// 会清除 settings 表中的代理状态，下次启动不会自动恢复。
    pub async fn stop_with_restore(&self) -> Result<(), ProxyServiceError> {
        // PERF-07: keep the router so its in-memory health is cleared too.
        let router = self.current_router().await;
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        // 2. 恢复原始 Live 配置
        self.restore_live_configs().await?;

        // 3. 清除 proxy_config 表中的接管状态（兼容旧版）
        crate::commands::run_blocking(|| self.db.set_live_takeover_active_sync(false))
            .map_err(|e| proxy_err!("proxy.clearTakeoverStateFailed", e))?;

        // 4. 清除所有应用的 enabled 状态（用户手动关闭，不需要下次自动恢复）
        for live in app_live::takeover_apps() {
            let app = live.app();
            let app_type = app.as_str();
            if let Ok(mut config) =
                crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type))
            {
                if config.enabled {
                    config.enabled = false;
                    if let Err(e) = crate::commands::run_blocking(|| {
                        self.db.update_proxy_config_for_app(config)
                    }) {
                        log::warn!("清除 {app_type} enabled 状态失败: {e}");
                    }
                }
            }
        }

        // 5. 删除备份
        crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync())
            .map_err(|e| proxy_err!("proxy.deleteBackupFailed", e))?;

        // 6. 重置健康状态（让健康徽章恢复为正常）
        self.clear_provider_health(router, None)
            .await
            .map_err(|e| proxy_err!("proxy.resetHealthFailed", e))?;

        // 注意：不清除故障转移队列和开关状态，保留供下次开启代理时使用
        log::info!("代理已停止，Live 配置已恢复");
        Ok(())
    }

    /// 停止代理服务器（恢复 Live 配置，但保留 settings 表中的代理状态）
    ///
    /// 用于程序正常退出时，保留代理状态以便下次启动时自动恢复
    pub async fn stop_with_restore_keep_state(&self) -> Result<(), ProxyServiceError> {
        // PERF-07: keep the router so its in-memory health is cleared too.
        let router = self.current_router().await;
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        // 2. 恢复原始 Live 配置
        self.restore_live_configs().await?;

        // 3. 更新 proxy_config 表中的 live_takeover_active 标志（兼容旧版）
        //    注意：保留 proxy_config.enabled 状态，下次启动时自动恢复
        if let Ok(mut config) = crate::commands::run_blocking(|| self.db.get_proxy_config()) {
            config.live_takeover_active = false;
            let _ = crate::commands::run_blocking(|| self.db.update_proxy_config(config));
        }

        // 4. 删除备份（Live 配置已恢复，备份不再需要）
        crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync())
            .map_err(|e| proxy_err!("proxy.deleteBackupFailed", e))?;

        // 5. 重置健康状态
        self.clear_provider_health(router, None)
            .await
            .map_err(|e| proxy_err!("proxy.resetHealthFailed", e))?;

        log::info!("代理已停止，Live 配置已恢复（保留代理状态，下次启动将自动恢复）");
        Ok(())
    }

    /// 获取服务器状态
    pub async fn get_status(&self) -> Result<ProxyStatus, ProxyServiceError> {
        if let Some(server) = self.server.read().await.as_ref() {
            Ok(server.get_status().await)
        } else {
            // 服务器未运行时返回默认状态
            Ok(ProxyStatus {
                running: false,
                capture_active: crate::proxy::bridge_capture::enabled(),
                ..Default::default()
            })
        }
    }

    /// 获取代理配置
    pub async fn get_config(&self) -> Result<ProxyConfig, ProxyServiceError> {
        crate::commands::run_blocking(|| self.db.get_proxy_config())
            .map_err(|e| proxy_err!("proxy.getConfigFailed", e))
    }

    /// 更新代理配置
    pub async fn update_config(&self, config: &ProxyConfig) -> Result<(), ProxyServiceError> {
        // 记录旧配置用于判定是否需要重启
        let previous = crate::commands::run_blocking(|| self.db.get_proxy_config())
            .map_err(|e| proxy_err!("proxy.getConfigFailed", e))?;

        // 保存到数据库（保持 live_takeover_active 状态不变）
        let mut new_config = config.clone();
        new_config.live_takeover_active = previous.live_takeover_active;

        crate::commands::run_blocking(|| self.db.update_proxy_config(new_config.clone()))
            .map_err(|e| proxy_err!("proxy.saveConfigFailed", e))?;

        // 检查服务器当前状态
        let mut server_guard = self.server.write().await;
        if server_guard.is_none() {
            return Ok(());
        }

        // 判断是否需要重启（地址或端口变更）
        let require_restart = new_config.listen_address != previous.listen_address
            || new_config.listen_port != previous.listen_port;

        if require_restart {
            if let Some(server) = server_guard.take() {
                server
                    .stop()
                    .await
                    .map_err(|e| proxy_err!("proxy.stopBeforeRestartFailed", e))?;
            }

            let app_handle = self.app_handle.read().await.clone();
            let new_server = ProxyServer::new(new_config.clone(), self.db.clone(), app_handle);
            let info = new_server
                .start()
                .await
                .map_err(|e| proxy_err!("proxy.restartFailed", e))?;
            if let Err(e) = self
                .persist_ephemeral_listen_port_if_needed(&new_config, info.port)
                .await
            {
                let _ = new_server.stop().await;
                return Err(e);
            }

            *server_guard = Some(new_server);
            log::info!("代理配置已更新，服务器已自动重启应用最新配置");

            // 如果当前存在任意 app 的 Live 接管，需要同步更新 Live 中的代理地址（否则客户端仍指向旧端口）
            drop(server_guard);
            {
                let taken_over = self.takeover_enabled_apps().await;
                for app in &taken_over {
                    self.takeover_live_config_best_effort(app).await?;
                }
                let updated_any = !taken_over.is_empty();

                if updated_any {
                    log::info!("已同步更新 Live 配置中的代理地址");
                }
            }

            return Ok(());
        } else if let Some(server) = server_guard.as_ref() {
            server.apply_runtime_config(&new_config).await;
            log::info!("代理配置已实时应用，无需重启代理服务器");
        }

        Ok(())
    }

    /// 检查服务器是否正在运行
    pub async fn is_running(&self) -> bool {
        self.server.read().await.is_some()
    }

    /// Non-blocking [`ProxyService::is_running`] for sync callers such as the
    /// tray menu (FIX-05). Reports `false` while a start/stop holds the lock.
    pub fn is_running_now(&self) -> bool {
        self.server.try_read().map(|s| s.is_some()).unwrap_or(false)
    }

    /// 热更新熔断器配置
    ///
    /// 如果代理服务器正在运行，将新配置应用到所有已创建的熔断器实例
    pub async fn update_circuit_breaker_configs(
        &self,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), ProxyServiceError> {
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
    ) -> Result<(), ProxyServiceError> {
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

    /// Forget the in-memory breaker of a deleted provider (FIX-38). The DB health
    /// row is removed by `Database::delete_provider`.
    pub async fn forget_provider_breaker(&self, provider_id: &str, app_type: &str) {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .remove_provider_circuit_breaker(provider_id, app_type)
                .await;
        }
    }

    /// 重置指定 Provider 的熔断器
    ///
    /// 如果代理服务器正在运行，立即重置内存中的熔断器状态
    pub async fn reset_provider_circuit_breaker(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<(), ProxyServiceError> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .reset_provider_circuit_breaker(provider_id, app_type)
                .await;
            log::info!("已重置 Provider {provider_id} (app: {app_type}) 的熔断器");
        }
        Ok(())
    }

    /// FIX-32: live circuit-breaker statistics (None while stopped).
    pub async fn get_circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<crate::proxy::CircuitBreakerStats> {
        let server = self.server.read().await;
        server
            .as_ref()?
            .circuit_breaker_stats(provider_id, app_type)
            .await
    }
}

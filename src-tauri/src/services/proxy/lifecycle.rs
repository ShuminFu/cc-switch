//! Starting the proxy (optionally with live-config takeover).

#[allow(unused_imports)]
use super::*;

impl ProxyService {
    /// 启动代理服务器
    pub async fn start(&self) -> Result<ProxyServerInfo, String> {
        let _lifecycle = self.lifecycle.lock().await;
        // 1. 启动时自动设置 proxy_enabled = true
        let mut global_config = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| format!("获取全局代理配置失败: {e}"))?;

        if !global_config.proxy_enabled {
            global_config.proxy_enabled = true;
            self.db
                .update_global_proxy_config(global_config.clone())
                .await
                .map_err(|e| format!("更新代理总开关失败: {e}"))?;
        }

        // 2. 获取配置
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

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
        let app_handle = self.current_app_handle();
        let server = ProxyServer::with_shared_state(
            config.clone(),
            self.db.clone(),
            app_handle,
            self.shared_state.clone(),
        );
        let info = server
            .start()
            .await
            .map_err(|e| format!("启动代理服务器失败: {e}"))?;
        if let Err(e) = self
            .persist_ephemeral_listen_port_if_needed(&config, info.port)
            .await
        {
            let _ = server.stop().await;
            return Err(e);
        }

        // 5. 保存服务器实例
        *self.server.write().await = Some(server);

        // RT-01 / CA-18: opted-in additive providers and declarative apps.
        self.apply_passthrough_takeovers().await;

        log::info!("代理服务器已启动: {}:{}", info.address, info.port);
        crate::usage_events::notify_proxy_state_changed();
        Ok(info)
    }

    /// MO-01: start for `cc-switch-cli proxy serve`. Uses the stored proxy
    /// config with an optional listen override (not saved), leaves the
    /// desktop's proxy switch and live configs untouched, and does not apply
    /// passthrough takeovers (they rewrite this machine's CLI configs).
    pub async fn start_headless(
        &self,
        listen: Option<(String, u16)>,
        require_key_on_loopback: bool,
    ) -> Result<ProxyServerInfo, String> {
        let _lifecycle = self.lifecycle.lock().await;
        if self.server.read().await.is_some() {
            return Err("the proxy is already running in this process".into());
        }
        let mut config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("failed to read the proxy config: {e}"))?;
        if let Some((address, port)) = listen {
            config.listen_address = address;
            config.listen_port = port;
        }
        self.shared_state
            .remote
            .require_key_on_loopback
            .store(require_key_on_loopback, std::sync::atomic::Ordering::SeqCst);
        let server = ProxyServer::with_shared_state(
            config,
            self.db.clone(),
            None,
            self.shared_state.clone(),
        );
        let info = server.start().await.map_err(|e| e.to_string())?;
        *self.server.write().await = Some(server);
        log::info!("headless proxy listening on {}:{}", info.address, info.port);
        Ok(info)
    }

    /// Stop a [`Self::start_headless`] proxy without touching any setting.
    pub async fn stop_headless(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        let taken = self.server.write().await.take();
        match taken {
            Some(server) => server.stop().await.map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }

    /// Remote-access state (client-key failures, loopback policy, pause).
    pub fn remote_access(&self) -> &Arc<crate::proxy::access::RemoteAccessState> {
        &self.shared_state.remote
    }

    pub(crate) async fn persist_ephemeral_listen_port_if_needed(
        &self,
        config: &ProxyConfig,
        actual_port: u16,
    ) -> Result<(), String> {
        if config.listen_port != 0 {
            return Ok(());
        }

        let mut resolved_config = config.clone();
        resolved_config.listen_port = actual_port;
        self.db
            .update_proxy_config(resolved_config)
            .await
            .map_err(|e| format!("保存动态代理端口失败: {e}"))
    }

    pub(crate) async fn start_before_takeover_if_ephemeral_port(&self) -> Result<bool, String> {
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;
        if config.listen_port != 0 || self.is_running().await {
            return Ok(false);
        }

        self.start().await?;
        Ok(true)
    }

    /// 启动代理服务器（带 Live 配置接管）
    pub async fn start_with_takeover(&self) -> Result<ProxyServerInfo, String> {
        // 1. 备份各应用的 Live 配置
        self.backup_live_configs().await?;

        // 2. 同步 Live 配置中的 Token 到数据库（确保代理能读到最新的 Token）
        if let Err(e) = self.sync_live_to_providers().await {
            // 同步失败时尚未写入接管配置，但备份可能包含敏感信息，尽量清理
            if let Err(clean_err) = self.db.delete_all_live_backups().await {
                log::warn!("清理 Live 备份失败: {clean_err}");
            }
            return Err(e);
        }

        // 端口 0 需要先启动代理拿到 OS 分配的真实端口，否则接管 Live 配置会写出 :0。
        let started_proxy_before_takeover =
            match self.start_before_takeover_if_ephemeral_port().await {
                Ok(started) => started,
                Err(e) => {
                    if let Err(clean_err) = self.db.delete_all_live_backups().await {
                        log::warn!("清理 Live 备份失败: {clean_err}");
                    }
                    return Err(e);
                }
            };

        // 3. 在写入接管配置之前先落盘接管标志：
        //    这样即使在接管过程中断电/kill，下次启动也能检测到并自动恢复。
        if let Err(e) = self.db.set_live_takeover_active(true).await {
            if let Err(clean_err) = self.db.delete_all_live_backups().await {
                log::warn!("清理 Live 备份失败: {clean_err}");
            }
            if started_proxy_before_takeover {
                let _ = self.stop().await;
            }
            return Err(format!("设置接管状态失败: {e}"));
        }

        // 4. 接管各应用的 Live 配置（写入代理地址，清空 Token）
        if let Err(e) = self.takeover_live_configs().await {
            // 接管失败（可能是部分写入），尝试恢复原始配置；若恢复失败则保留标志与备份，等待下次启动自动恢复。
            log::error!("接管 Live 配置失败，尝试恢复原始配置: {e}");
            match self.restore_live_configs().await {
                Ok(()) => {
                    let _ = self.db.set_live_takeover_active(false).await;
                    let _ = self.db.delete_all_live_backups().await;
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
                        let _ = self.db.set_live_takeover_active(false).await;
                        let _ = self.db.delete_all_live_backups().await;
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
}

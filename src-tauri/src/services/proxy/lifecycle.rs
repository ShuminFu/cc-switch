//! Proxy server lifecycle (start/stop/quit restore), status and circuit-breaker wiring.

use super::*;

impl ProxyService {
    /// 设置 AppHandle（在应用初始化时调用）
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        futures::executor::block_on(async {
            *self.app_handle.write().await = Some(handle);
        });
    }

    pub(crate) async fn lock_switch_for_app(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    /// 启动代理服务器
    pub async fn start(&self) -> Result<ProxyServerInfo, String> {
        let _lifecycle = self.lifecycle.lock().await;
        self.start_locked().await
    }

    /// [`Self::start`] for a caller that already holds `self.lifecycle`.
    pub(super) async fn start_locked(&self) -> Result<ProxyServerInfo, String> {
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
        let app_handle = self.app_handle.read().await.clone();
        let server = ProxyServer::new(config.clone(), self.db.clone(), app_handle);
        let info = server.start().await.map_err(|e| {
            #[cfg(test)]
            self.failed_starts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            format!("启动代理服务器失败: {e}")
        })?;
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
    ) -> Result<(), String> {
        if config.listen_port != 0 {
            return Ok(());
        }

        self.db
            .set_listen_port(actual_port)
            .await
            .map_err(|e| format!("保存动态代理端口失败: {e}"))
    }

    /// 获取各应用的接管状态（是否改写该应用的 Live 配置指向本地代理）
    pub async fn get_takeover_status(&self) -> Result<ProxyTakeoverStatus, String> {
        // 从 proxy_config.enabled 读取（优先），兼容旧的 live_backup 备份检测
        let claude_enabled = self
            .db
            .get_proxy_config_for_app("claude")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        let codex_enabled = self
            .db
            .get_proxy_config_for_app("codex")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        let gemini_enabled = self
            .db
            .get_proxy_config_for_app("gemini")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        let grokbuild_enabled = self
            .db
            .get_proxy_config_for_app("grokbuild")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        // OpenCode and OpenClaw don't support proxy features, always return false
        let opencode_enabled = false;
        let openclaw_enabled = false;

        Ok(ProxyTakeoverStatus {
            claude: claude_enabled,
            codex: codex_enabled,
            gemini: gemini_enabled,
            grokbuild: grokbuild_enabled,
            opencode: opencode_enabled,
            openclaw: openclaw_enabled,
        })
    }

    /// 停止代理服务器
    pub async fn stop(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_locked().await
    }

    /// Stop the server unless an app's takeover is on, deciding under the
    /// lifecycle lock (CCS-223 follow-up). A profile apply decides the proxy is
    /// unused before it stops it, so a takeover enabled in between would lose
    /// its server to a plain [`Self::stop`]. Returns whether it stopped. When
    /// the takeover flags cannot be read the server keeps running, since a
    /// takeover may still need it, and the read error is returned.
    pub async fn stop_unless_taken_over(&self) -> Result<bool, String> {
        let _lifecycle = self.lifecycle.lock().await;
        let taken_over = self
            .db
            .is_live_takeover_active()
            .await
            .map_err(|e| format!("读取代理接管状态失败，代理服务保持运行: {e}"))?;
        if taken_over {
            log::info!("代理接管已重新开启，保持代理服务运行");
            return Ok(false);
        }
        self.stop_locked().await.map(|()| true)
    }

    /// The stop command's server stop (CCS-223 follow-up): refused while an
    /// app's takeover is on, checked and stopped under the lifecycle lock by
    /// [`Self::stop_unless_taken_over`], so a takeover enabled while the
    /// command waited for the lock keeps its server.
    pub async fn stop_server_unless_taken_over(&self) -> Result<(), String> {
        if self.stop_unless_taken_over().await? {
            Ok(())
        } else {
            Err(
                "仍有应用处于代理接管状态，请先在设置中关闭对应应用接管后再停止本地路由。"
                    .to_string(),
            )
        }
    }

    /// [`Self::stop`] for a caller that already holds `self.lifecycle`.
    pub(super) async fn stop_locked(&self) -> Result<(), String> {
        if let Some(server) = self.server.write().await.take() {
            server
                .stop()
                .await
                .map_err(|e| format!("停止代理服务器失败: {e}"))?;

            // 停止时设置 proxy_enabled = false
            let mut global_config = self
                .db
                .get_global_proxy_config()
                .await
                .map_err(|e| format!("获取全局代理配置失败: {e}"))?;

            if global_config.proxy_enabled {
                global_config.proxy_enabled = false;
                if let Err(e) = self.db.update_global_proxy_config(global_config).await {
                    log::warn!("更新代理总开关失败: {e}");
                }
            }

            log::info!("代理服务器已停止");
            Ok(())
        } else {
            Err("代理服务器未运行".to_string())
        }
    }

    /// 停止代理服务器（恢复 Live 配置，用户手动关闭时使用）
    ///
    /// 会清除 settings 表中的代理状态，下次启动不会自动恢复。
    pub async fn stop_with_restore(&self) -> Result<(), String> {
        // Held across the teardown too: a takeover enabled meanwhile would
        // otherwise restart the server and then have its live config restored.
        let _lifecycle = self.lifecycle.lock().await;
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop_locked().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        // 2-4. 逐个应用（持有该应用切换锁）恢复 Live、删除备份并清除 enabled 状态
        //      （用户手动关闭，不需要下次自动恢复）。失败的应用保留备份与 enabled。
        let teardown = self.teardown_all_apps(TeardownMode::ClearEnabled).await;

        // 5. 重置健康状态（让健康徽章恢复为正常）
        self.db
            .clear_all_provider_health()
            .await
            .map_err(|e| format!("重置健康状态失败: {e}"))?;
        teardown?;

        // 注意：不清除故障转移队列和开关状态，保留供下次开启代理时使用
        log::info!("代理已停止，Live 配置已恢复");
        Ok(())
    }

    /// 停止代理服务器（恢复 Live 配置，但保留 settings 表中的代理状态）
    ///
    /// 用于程序正常退出时，保留代理状态以便下次启动时自动恢复
    pub async fn stop_with_restore_keep_state(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop_locked().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        // 2-4. 逐个应用（持有该应用切换锁）恢复 Live 并删除备份；保留
        //      proxy_config.enabled 状态，下次启动时自动恢复。
        //    （不再回写旧版 ProxyConfig：它只读 claude 行，回写会把 Claude 的
        //    重试/超时复制到所有应用行。）
        let teardown = self.teardown_all_apps(TeardownMode::KeepEnabled).await;

        // 5. 重置健康状态
        self.db
            .clear_all_provider_health()
            .await
            .map_err(|e| format!("重置健康状态失败: {e}"))?;
        teardown?;

        log::info!("代理已停止，Live 配置已恢复（保留代理状态，下次启动将自动恢复）");
        Ok(())
    }

    /// Take over again, at launch, the apps whose takeover flag is set.
    ///
    /// The server is started first. If that fails (the instance being replaced
    /// still holds the port, or another IO error) it is tried once more after a
    /// short delay; if it fails again every flag is kept, so the next launch
    /// tries again. When an app's own takeover then fails, its flag is cleared
    /// only if its live config is missing or does not parse, which every launch
    /// would hit again; after an IO error (a sharing violation, a permission
    /// error on the live file) or any other failure the flag is kept for the
    /// next launch. Failures are returned and reported with one
    /// [`EVENT_TAKEOVER_RESTORE_FAILED`] event.
    pub async fn restore_takeover_on_startup(&self, apps: &[&str]) -> Vec<TakeoverRestoreFailure> {
        self.restore_takeover_with_retry_delay(apps, STARTUP_START_RETRY_DELAY)
            .await
    }

    pub(super) async fn restore_takeover_with_retry_delay(
        &self,
        apps: &[&str],
        retry_delay: std::time::Duration,
    ) -> Vec<TakeoverRestoreFailure> {
        self.restore_takeover_with_retry_wait(apps, move || tokio::time::sleep(retry_delay))
            .await
    }

    /// [`Self::restore_takeover_on_startup`] with the wait before the start
    /// retry given by the caller: a delay, or a gate a test opens once it has
    /// acted inside the retry window (CCS-223 follow-up).
    pub(super) async fn restore_takeover_with_retry_wait<W, F>(
        &self,
        apps: &[&str],
        retry_wait: W,
    ) -> Vec<TakeoverRestoreFailure>
    where
        W: FnOnce() -> F,
        F: std::future::Future<Output = ()>,
    {
        if apps.is_empty() {
            return Vec::new();
        }
        let started = match self.start_unless_takeovers_turned_off(apps).await {
            Err(e) => {
                log::warn!("启动时启动代理服务器失败，稍后重试一次: {e}");
                retry_wait().await;
                self.start_unless_takeovers_turned_off(apps).await
            }
            started => started,
        };

        let mut failures = Vec::new();
        match started {
            Ok(false) => log::info!("{apps:?} 的接管已在启动期间关闭，不再启动代理服务器"),
            Err(e) => {
                log::error!(
                    "启动时无法启动代理服务器，保留 {apps:?} 的接管状态，下次启动再试: {e}"
                );
                for app in apps {
                    if self.takeover_flag_set(app).await {
                        failures.push(TakeoverRestoreFailure {
                            app_type: app.to_string(),
                            code: RESTORE_FAILED_SERVER_START,
                            error: e.clone(),
                            enabled_kept: true,
                        });
                    }
                }
            }
            Ok(true) => {
                for app in apps {
                    let e = match self.restore_takeover_for_app(app).await {
                        Ok(true) => {
                            log::info!("✓ 已恢复 {app} 的代理接管状态");
                            continue;
                        }
                        Ok(false) => {
                            log::info!("{app} 的接管已在启动期间关闭，跳过恢复");
                            continue;
                        }
                        Err(e) => e,
                    };
                    log::error!("✗ 恢复 {app} 的代理接管状态失败: {e}");
                    // Only a broken live config clears the flag (every launch
                    // would fail on it again); an IO error keeps it.
                    let broken = AppType::from_str(app)
                        .is_ok_and(|app_type| self.live_config_is_broken(&app_type));
                    let enabled_kept = if broken {
                        let cleared = self.set_takeover_for_app(app, false).await;
                        if let Err(clear_err) = &cleared {
                            log::error!("清除 {app} 代理状态失败: {clear_err}");
                        }
                        cleared.is_err()
                    } else {
                        log::warn!("{app} 的 Live 配置完好，保留接管状态，下次启动再试");
                        true
                    };
                    failures.push(TakeoverRestoreFailure {
                        app_type: app.to_string(),
                        code: if broken {
                            RESTORE_FAILED_LIVE_CONFIG
                        } else {
                            RESTORE_FAILED_TAKEOVER
                        },
                        error: e,
                        enabled_kept,
                    });
                }
            }
        }

        if !failures.is_empty() {
            // Kept until the UI takes them: the event is lost when it comes
            // before the UI listens (CCS-223 follow-up).
            self.restore_failures
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(failures.iter().cloned());
            self.emit_event(
                EVENT_TAKEOVER_RESTORE_FAILED,
                json!({ "failures": failures }),
            )
            .await;
        }
        failures
    }

    /// Take the launch restore failures not taken yet, each exactly once.
    pub fn take_restore_failures(&self) -> Vec<TakeoverRestoreFailure> {
        std::mem::take(
            &mut *self
                .restore_failures
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// The launch start and its retry: skipped (Ok(false)) when none of `apps`
    /// has its takeover flag set any more, read under the lifecycle lock,
    /// because the user turned them off or stopped the proxy since launch read
    /// the flags (CCS-223 follow-up).
    async fn start_unless_takeovers_turned_off(&self, apps: &[&str]) -> Result<bool, String> {
        let _lifecycle = self.lifecycle.lock().await;
        for app in apps {
            if self.takeover_flag_set(app).await {
                return self.start_locked().await.map(|_| true);
            }
        }
        Ok(false)
    }

    async fn takeover_flag_set(&self, app_type: &str) -> bool {
        self.db
            .get_proxy_config_for_app(app_type)
            .await
            .is_ok_and(|config| config.enabled)
    }

    /// Send an event to the frontend; a no-op until the AppHandle is set.
    pub(super) async fn emit_event(&self, event: &str, payload: Value) {
        #[cfg(test)]
        self.emitted_events
            .lock()
            .expect("event recorder")
            .push((event.to_string(), payload.clone()));
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            if let Err(e) = handle.emit(event, payload) {
                log::warn!("发送 {event} 事件失败: {e}");
            }
        }
    }

    #[cfg(test)]
    pub(super) fn emitted_events(&self) -> Vec<(String, Value)> {
        self.emitted_events.lock().expect("event recorder").clone()
    }

    /// How many server starts have failed (tests act inside the retry window).
    #[cfg(test)]
    pub(super) fn failed_starts(&self) -> usize {
        self.failed_starts.load(std::sync::atomic::Ordering::SeqCst)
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
    /// The running server's failover switch manager (`None` when stopped).
    pub async fn failover_switch_manager(
        &self,
    ) -> Option<Arc<crate::proxy::failover_switch::FailoverSwitchManager>> {
        self.server
            .read()
            .await
            .as_ref()
            .map(|server| server.failover_switch_manager())
    }

    /// Live breaker state of a provider; None while the proxy is stopped or the
    /// provider has not served traffic since it started.
    pub async fn get_circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<crate::proxy::CircuitBreakerStats> {
        let server = self.server.read().await;
        server
            .as_ref()?
            .get_circuit_breaker_stats(provider_id, app_type)
            .await
    }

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
}

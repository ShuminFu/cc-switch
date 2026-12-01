//! Live-config takeover: per-app enable / disable, proxy URLs, rewriting
//! every taken-over app's live config and syncing live tokens back.

use super::*;
use crate::services::proxy::error::{proxy_err, ProxyServiceError};

impl ProxyService {
    pub(super) fn get_current_provider_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<Option<Provider>, ProxyServiceError> {
        let Some(current_id) = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| {
                proxy_err!(
                    "takeover.getCurrentProviderFailed",
                    app_type = format!("{:?}", app_type),
                    e
                )
            })?
        else {
            return Ok(None);
        };

        self.db
            .get_provider_by_id(&current_id, app_type.as_str())
            .map_err(|e| {
                proxy_err!(
                    "takeover.readCurrentProviderFailed",
                    app_type = format!("{:?}", app_type),
                    e
                )
            })
    }

    pub(super) async fn refresh_active_target_from_current_provider(&self, app_type: &AppType) {
        let Ok(Some(provider)) = self.get_current_provider_for_app(app_type) else {
            return;
        };
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .set_active_target(app_type.as_str(), &provider.id, &provider.name)
                .await;
        }
    }

    pub(super) fn require_current_provider_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<Provider, ProxyServiceError> {
        self.get_current_provider_for_app(app_type)?.ok_or_else(|| {
            proxy_err!(
                "takeover.currentProviderMissing",
                app_type = format!("{:?}", app_type)
            )
        })
    }

    /// 获取各应用的接管状态（是否改写该应用的 Live 配置指向本地代理）
    pub async fn get_takeover_status(&self) -> Result<ProxyTakeoverStatus, ProxyServiceError> {
        // 从 proxy_config.enabled 读取；不支持代理的应用（OpenCode / OpenClaw …）恒为 false
        let mut status = serde_json::to_value(ProxyTakeoverStatus::default())
            .map_err(|e| proxy_err!("takeover.buildStateFailed", e))?;
        for app in self.takeover_enabled_apps().await {
            status[app.as_str()] = Value::Bool(true);
        }
        serde_json::from_value(status).map_err(|e| proxy_err!("takeover.buildStateFailed", e))
    }

    /// Takeover-capable apps whose `proxy_config.enabled` is set.
    pub(super) async fn takeover_enabled_apps(&self) -> Vec<AppType> {
        let mut enabled = Vec::new();
        for live in app_live::takeover_apps() {
            let app = live.app();
            if crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app.as_str()))
                .map(|c| c.enabled)
                .unwrap_or(false)
            {
                enabled.push(app);
            }
        }
        enabled
    }

    /// 为指定应用开启/关闭 Live 接管
    ///
    /// - 开启：自动启动代理服务，仅接管当前 app 的 Live 配置
    /// - 关闭：仅恢复当前 app 的 Live 配置；若无其它接管，则自动停止代理服务
    pub async fn set_takeover_for_app(
        &self,
        app_type: &str,
        enabled: bool,
    ) -> Result<(), ProxyServiceError> {
        let app =
            AppType::from_str(app_type).map_err(|e| proxy_err!("common.invalidAppType", e))?;
        let app_type_str = app.as_str();
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;

        if enabled {
            // 1) 代理服务未运行则自动启动
            if !self.is_running().await {
                self.start().await?;
            }

            // 2) 已接管则直接返回（幂等）；但如果缺少备份或占位符残留，需要重建接管
            let current_config =
                crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type_str))
                    .map_err(|e| proxy_err!("takeover.getAppConfigFailed", app_type_str, e))?;

            let mut restore_existing_backup_before_takeover = false;
            if current_config.enabled {
                let has_backup = match crate::commands::run_blocking(|| {
                    self.db.get_live_backup_sync(app_type_str)
                }) {
                    Ok(v) => v.is_some(),
                    Err(e) => {
                        log::warn!("读取 {app_type_str} 备份失败（将继续重建接管）: {e}");
                        false
                    }
                };
                let live_matches_current_proxy =
                    match self.live_takeover_matches_current_proxy(&app).await {
                        Ok(value) => value,
                        Err(e) => {
                            log::warn!("检测 {app_type_str} 接管配置失败（将继续重建接管）: {e}");
                            false
                        }
                    };

                // 必须 backup 存在，且 live 确实指向当前代理地址，才算真接管。
                // 只看占位符会把半接管/旧端口残留误判为可复用，导致开启接管后
                // live 文件仍停留在普通供应商配置。
                if has_backup && live_matches_current_proxy {
                    self.refresh_active_target_from_current_provider(&app).await;
                    return Ok(());
                }
                restore_existing_backup_before_takeover = has_backup;

                log::warn!(
                    "{app_type_str} 标记为已接管，但 backup={has_backup} live_matches_current_proxy={live_matches_current_proxy}，正在重新接管并补齐 Live"
                );
            }

            // 3) 备份 Live 配置（严格：目标 app 不存在则报错）
            if restore_existing_backup_before_takeover {
                self.restore_live_config_for_app_inner(&app).await?;
            } else {
                self.backup_live_config_strict(&app).await?;

                // 4) 同步 Live Token 到数据库（仅当前 app）
                if let Err(e) = self.sync_live_to_provider(&app).await {
                    let _ =
                        crate::commands::run_blocking(|| self.db.delete_live_backup(app_type_str));
                    return Err(e);
                }
            }

            // 5) 写入接管配置（仅当前 app）
            if let Err(e) = self.takeover_live_config_strict(&app).await {
                log::error!("{app_type_str} 接管 Live 配置失败，尝试恢复: {e}");
                match self.restore_live_config_for_app_inner(&app).await {
                    Ok(()) => {
                        // 恢复成功才清理备份，避免失败场景下丢失唯一可回滚来源
                        let _ = crate::commands::run_blocking(|| {
                            self.db.delete_live_backup(app_type_str)
                        });
                    }
                    Err(restore_err) => {
                        log::error!(
                            "{app_type_str} 恢复 Live 配置失败，将保留备份以便下次启动恢复: {restore_err}"
                        );
                    }
                }
                return Err(e);
            }

            // 6) 设置 proxy_config.enabled = true
            let mut updated_config =
                crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type_str))
                    .map_err(|e| proxy_err!("takeover.getAppConfigFailed", app_type_str, e))?;
            updated_config.enabled = true;
            crate::commands::run_blocking(|| self.db.update_proxy_config_for_app(updated_config))
                .map_err(|e| proxy_err!("takeover.setEnabledFailed", app_type_str, e))?;

            // 7) 兼容旧逻辑：写入 any-of 标志（失败不影响功能）
            let _ = crate::commands::run_blocking(|| self.db.set_live_takeover_active_sync(true));

            self.refresh_active_target_from_current_provider(&app).await;

            // 8) Warn if the current provider is official (risk of account ban via proxy)
            if let Ok(Some(current_id)) =
                crate::settings::get_effective_current_provider(&self.db, &app)
            {
                if let Ok(Some(provider)) = self.db.get_provider_by_id(&current_id, app_type_str) {
                    if provider.category.as_deref() == Some("official")
                        && !crate::services::provider::official_provider_supports_proxy_takeover(
                            &app, &provider,
                        )
                    {
                        if let Some(handle) = self.app_handle.read().await.as_ref() {
                            let _ = handle.emit(
                                "proxy-official-warning",
                                serde_json::json!({
                                    "appType": app_type_str,
                                    "providerName": provider.name,
                                }),
                            );
                        }
                    }
                }
            }

            return Ok(());
        }

        // 关闭接管：检查 enabled 状态
        let current_config =
            crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type_str))
                .map_err(|e| proxy_err!("takeover.getAppConfigFailed", app_type_str, e))?;

        if !current_config.enabled {
            return Ok(()); // 未接管，幂等返回
        }

        // 1) 恢复 Live 配置
        //
        // 必须走 with_fallback 版本：备份 → SSOT → 清理占位符 的三层兜底。
        // 简版 restore_live_config_for_app 在备份缺失时会静默 Ok(())，
        // 留下接管时写入的占位符（代理地址/PROXY_MANAGED token），客户端无法工作。
        self.restore_live_config_for_app_with_fallback_inner(&app)
            .await?;

        // 2) 删除该 app 的备份（避免长期存储敏感 Token）
        crate::commands::run_blocking(|| self.db.delete_live_backup(app_type_str))
            .map_err(|e| proxy_err!("takeover.deleteLiveBackupFailed", app_type_str, e))?;

        // 3) 设置 proxy_config.enabled = false
        let mut updated_config =
            crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type_str))
                .map_err(|e| proxy_err!("takeover.getAppConfigFailed", app_type_str, e))?;
        updated_config.enabled = false;
        crate::commands::run_blocking(|| self.db.update_proxy_config_for_app(updated_config))
            .map_err(|e| proxy_err!("takeover.clearEnabledFailed", app_type_str, e))?;

        // 4) 清除该应用的健康状态（关闭代理时重置队列状态）
        let router = self.current_router().await;
        self.clear_provider_health(router, Some(app_type_str))
            .await
            .map_err(|e| proxy_err!("takeover.clearHealthFailed", app_type_str, e))?;

        // 5) 若无其它接管，更新旧标志，并停止代理服务
        // 检查是否还有其它 app 的 enabled = true
        let any_enabled = crate::commands::run_blocking(|| self.db.is_live_takeover_active())
            .map_err(|e| proxy_err!("takeover.checkStateFailed", e))?;

        if !any_enabled {
            let _ = crate::commands::run_blocking(|| self.db.set_live_takeover_active_sync(false));

            if self.is_running().await {
                // 此时没有任何 app 处于接管状态，停止服务即可
                let _ = self.stop().await;
            }
        }

        Ok(())
    }

    /// 同步关闭指定应用的 Live 接管（恢复配置并清标志，不停止代理服务）。
    ///
    /// 用于 `ProfileService::apply` 等 sync 路径：调用者所在线程可能没有 Tokio
    /// runtime，无法执行 `set_takeover_for_app(false)` 里的停止服务/等待任务等
    /// Tokio IO。这里只恢复 Live 文件、删除备份、清除 DB 接管标志，让后续
    /// `ProviderService::switch` 能正常写入官方供应商配置。
    ///
    /// 代理服务本身保持运行；当最后一个应用也关闭接管后，下次用户手动关闭
    /// 代理或程序退出时会自然停止。
    pub fn disable_takeover_for_app_sync(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        // FIX-05: drive the async body via `block_on_runtime` (no futures executor).
        super::block_on_runtime(self.disable_takeover_for_app(app_type))
    }

    /// Async body of [`Self::disable_takeover_for_app_sync`].
    pub async fn disable_takeover_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let app_type_str = app_type.as_str();

        // 1) 恢复原始 Live 配置（备份 → SSOT → 清理占位符 三层兜底）
        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await
            .map_err(|e| proxy_err!("takeover.restoreLiveFailed", app_type_str, e))?;

        // 2) 删除该 app 的备份
        crate::commands::run_blocking(|| self.db.delete_live_backup(app_type_str))
            .map_err(|e| proxy_err!("takeover.deleteLiveBackupFailed", app_type_str, e))?;

        // 3) 设置 proxy_config.enabled = false
        let mut config =
            crate::commands::run_blocking(|| self.db.get_proxy_config_for_app(app_type_str))
                .map_err(|e| proxy_err!("takeover.getAppConfigFailed", app_type_str, e))?;
        if config.enabled {
            config.enabled = false;
            crate::commands::run_blocking(|| self.db.update_proxy_config_for_app(config))
                .map_err(|e| proxy_err!("takeover.clearEnabledFailed", app_type_str, e))?;
        }

        // 4) 清除该应用的健康状态
        let router = self.current_router().await;
        self.clear_provider_health(router, Some(app_type_str))
            .await
            .map_err(|e| proxy_err!("takeover.clearHealthFailed", app_type_str, e))?;

        // 5) 清旧标志
        let _ = crate::commands::run_blocking(|| self.db.set_live_takeover_active_sync(false));

        Ok(())
    }

    /// 同步 Live 配置中的 Token 到数据库
    ///
    /// 在清空 Live Token 之前调用，确保数据库中的 Provider 配置有最新的 Token。
    /// 这样代理才能从数据库读取到正确的认证信息。
    pub(super) async fn sync_live_to_provider(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let live_config = crate::services::app_registry::get(app_type)
            .takeover()
            .ok_or_else(app_live::unsupported)?
            .read(self)?;

        self.sync_live_config_to_provider(app_type, &live_config)
            .await
    }

    pub(super) async fn sync_live_config_to_provider(
        &self,
        app_type: &AppType,
        live_config: &Value,
    ) -> Result<(), ProxyServiceError> {
        match crate::services::app_registry::get(app_type).takeover() {
            Some(live) => live.sync_live_to_provider(self, live_config),
            None => Ok(()),
        }
    }

    pub(super) async fn sync_live_to_providers(&self) -> Result<(), ProxyServiceError> {
        for live in app_live::takeover_apps() {
            if let Ok(live_config) = live.read(self) {
                live.sync_live_to_provider(self, &live_config)?;
            }
        }

        log::info!("Live 配置 Token 同步完成");
        Ok(())
    }

    /// 构造写入 Live 的代理地址（处理 0.0.0.0 / IPv6 等特殊情况）
    pub(super) async fn build_proxy_urls(&self) -> Result<(String, String), ProxyServiceError> {
        let config = crate::commands::run_blocking(|| self.db.get_proxy_config())
            .map_err(|e| proxy_err!("proxy.getConfigFailed", e))?;

        // listen_address 可能是 0.0.0.0（用于监听所有网卡），但客户端无法用 0.0.0.0 连接；
        // 因此写回到各应用配置时，优先使用本机回环地址。
        let connect_host = match config.listen_address.as_str() {
            "0.0.0.0" => "127.0.0.1".to_string(),
            "::" => "::1".to_string(),
            _ => config.listen_address.clone(),
        };
        let connect_host_for_url = if connect_host.contains(':') && !connect_host.starts_with('[') {
            format!("[{connect_host}]")
        } else {
            connect_host
        };

        let mut listen_port = config.listen_port;
        if let Some(server) = self.server.read().await.as_ref() {
            let status = server.get_status().await;
            if status.running {
                listen_port = status.port;
            }
        }
        if listen_port == 0 {
            return Err(proxy_err!("takeover.portZeroNotRunning"));
        }

        let proxy_origin = format!("http://{}:{}", connect_host_for_url, listen_port);
        let proxy_url = proxy_origin.clone();
        let proxy_codex_base_url = format!("{}/v1", proxy_origin.trim_end_matches('/'));

        Ok((proxy_url, proxy_codex_base_url))
    }

    /// All per-app takeover endpoints (see [`app_live::TakeoverUrls`]).
    pub(crate) async fn takeover_urls(&self) -> Result<app_live::TakeoverUrls, ProxyServiceError> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
        Ok(app_live::TakeoverUrls {
            proxy_url,
            proxy_codex_base_url,
            proxy_grok_base_url,
        })
    }

    /// 接管各应用的 Live 配置（写入代理地址）
    ///
    /// 代理服务器的路由已经根据 API 端点自动区分应用类型：
    /// - `/v1/messages` → Claude
    /// - `/v1/chat/completions`, `/v1/responses` → Codex
    /// - `/v1beta/*` → Gemini
    ///
    /// 因此不需要在 URL 中添加应用前缀。
    pub(super) async fn takeover_live_configs(&self) -> Result<(), ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        for live in app_live::takeover_apps() {
            live.apply_takeover(self, &urls, app_live::TakeoverMode::IfPresent)?;
            self.record_takeover_snapshot(&live.app(), true);
        }
        Ok(())
    }

    /// 接管指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    pub(super) async fn takeover_live_config_strict(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        crate::services::app_registry::get(app_type).apply_takeover(
            self,
            &urls,
            app_live::TakeoverMode::Strict,
        )?;
        self.record_takeover_snapshot(app_type, true);
        Ok(())
    }

    /// 接管指定应用的 Live 配置（尽力而为：配置不存在/读取失败则跳过）
    pub(super) async fn takeover_live_config_best_effort(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        match crate::services::app_registry::get(app_type).takeover() {
            Some(live) => {
                live.apply_takeover(self, &urls, app_live::TakeoverMode::BestEffort)?;
                self.record_takeover_snapshot(app_type, true);
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// FEAT-03: rewrite the live config of every taken-over app, e.g. after the
    /// access token was rotated, so clients pick up the new token.
    pub async fn reapply_takeover_for_active_apps(&self) -> Result<(), ProxyServiceError> {
        for live in crate::services::app_registry::all().filter_map(|a| a.takeover()) {
            let app = live.app();
            let has_backup =
                crate::commands::run_blocking(|| self.db.get_live_backup_sync(app.as_str()))
                    .ok()
                    .flatten()
                    .is_some();
            if has_backup || self.detect_takeover_in_live_config_for_app(&app) {
                self.takeover_live_config_best_effort(&app).await?;
            }
        }
        Ok(())
    }
}

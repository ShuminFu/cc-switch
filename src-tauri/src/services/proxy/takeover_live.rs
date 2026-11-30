//! 接管期间 Live 配置的备份 / 接管写入 / 恢复（REF-11）。
//!
//! 各应用的差异在 `live_adapter.rs` 的 `AppLiveAdapter` 中；这里只编排
//! 「备份 → 写入接管配置 → 恢复（备份 → SSOT → 清理占位符）」的流程。
//! 从 `services/proxy.rs` 拆出；生命周期入口（start / stop / set_takeover_for_app）仍在父模块。

#[allow(unused_imports)]
use super::*;

impl ProxyService {
    /// 备份各应用的 Live 配置
    pub(super) async fn backup_live_configs(&self) -> Result<(), String> {
        for adapter in live_adapter::live_adapters() {
            let app = adapter.app();
            let name = app.as_str();
            let Ok(config) = adapter.read_live(self) else {
                continue;
            };
            // 跳过已被代理接管的 Live：避免把代理占位符当作"原始 Live"存进备份槽。
            // 否则下次 start_with_takeover 在异常历史状态下（Live 已是占位符）再次
            // 调用本函数，会用代理配置覆盖一个原本正常的备份；之后 stop 恢复时
            // 即便走到备份路径也会把代理占位符再写回 Live，永久卡在 127.0.0.1:15721。
            if Self::live_has_proxy_placeholder_for_app(&app, &config) {
                log::warn!("{name} Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live");
                continue;
            }
            let json_str = serde_json::to_string(&config)
                .map_err(|e| format!("序列化 {name} 配置失败: {e}"))?;
            self.db
                .save_live_backup(name, &json_str)
                .map_err(|e| format!("备份 {name} 配置失败: {e}"))?;
        }

        log::info!("已备份所有应用的 Live 配置");
        Ok(())
    }

    /// 备份指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    pub(super) async fn backup_live_config_strict(&self, app_type: &AppType) -> Result<(), String> {
        let config = live_adapter::require_live_adapter(app_type)?.read_live(self)?;
        let app_type_str = app_type.as_str();

        // 跳过已被代理接管的 Live：避免把代理占位符当作"原始 Live"存进备份槽
        // （见 backup_live_configs 中的注释）。
        if Self::live_has_proxy_placeholder_for_app(app_type, &config) {
            log::warn!(
                "{app_type_str} Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live"
            );
            return Ok(());
        }

        let json_str = serde_json::to_string(&config)
            .map_err(|e| format!("序列化 {app_type_str} 配置失败: {e}"))?;
        self.db
            .save_live_backup(app_type_str, &json_str)
            .map_err(|e| format!("备份 {app_type_str} 配置失败: {e}"))?;

        Ok(())
    }

    /// 构造写入 Live 的代理地址（处理 0.0.0.0 / IPv6 等特殊情况）
    pub(super) async fn build_proxy_urls(&self) -> Result<(String, String), String> {
        let config = self
            .db
            .get_proxy_config()
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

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
            return Err("代理监听端口为 0，但代理服务器尚未运行，无法生成接管地址".to_string());
        }

        let proxy_origin = format!("http://{}:{}", connect_host_for_url, listen_port);
        let proxy_url = proxy_origin.clone();
        let proxy_codex_base_url = format!("{}/v1", proxy_origin.trim_end_matches('/'));

        Ok((proxy_url, proxy_codex_base_url))
    }

    /// Gemini 接管：在 env 中写入代理地址与占位 key（保留其余 env 项）
    pub(super) fn apply_gemini_takeover_fields(config: &mut Value, proxy_url: &str) {
        if let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) {
            env.insert("GOOGLE_GEMINI_BASE_URL".to_string(), json!(proxy_url));
            env.insert("GEMINI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
        } else {
            config["env"] = json!({
                "GOOGLE_GEMINI_BASE_URL": proxy_url,
                "GEMINI_API_KEY": PROXY_TOKEN_PLACEHOLDER
            });
        }
    }

    pub(super) fn apply_grok_takeover_fields(
        config: &mut Value,
        proxy_base_url: &str,
    ) -> Result<(), String> {
        let config_toml = config
            .get("config")
            .and_then(Value::as_str)
            .ok_or_else(|| "Grok Build 配置缺少 config 字段".to_string())?;
        let updated = crate::grok_config::apply_proxy_takeover(
            config_toml,
            proxy_base_url,
            PROXY_TOKEN_PLACEHOLDER,
        )
        .map_err(|e| format!("更新 Grok Build 接管配置失败: {e}"))?;
        config["config"] = json!(updated);
        Ok(())
    }

    /// 接管各应用的 Live 配置（写入代理地址）
    ///
    /// 代理服务器的路由已经根据 API 端点自动区分应用类型：
    /// - `/v1/messages` → Claude
    /// - `/v1/chat/completions`, `/v1/responses` → Codex
    /// - `/v1beta/*` → Gemini
    ///
    /// 因此不需要在 URL 中添加应用前缀。
    pub(super) async fn takeover_live_configs(&self) -> Result<(), String> {
        let urls = self.takeover_urls().await?;
        for adapter in live_adapter::live_adapters() {
            if let Ok(live_config) = adapter.read_live(self) {
                self.apply_takeover_strict(adapter, live_config, &urls)?;
            }
        }
        Ok(())
    }

    pub(super) async fn takeover_urls(&self) -> Result<live_adapter::TakeoverUrls, String> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        Ok(live_adapter::TakeoverUrls::new(
            proxy_url,
            proxy_codex_base_url,
        ))
    }

    /// 用当前供应商改写已读取的 live 并落盘；缺少所需供应商或写入失败即报错
    pub(super) fn apply_takeover_strict(
        &self,
        adapter: &dyn live_adapter::AppLiveAdapter,
        mut live_config: Value,
        urls: &live_adapter::TakeoverUrls,
    ) -> Result<(), String> {
        let app = adapter.app();
        let provider = if adapter.takeover_uses_provider() {
            Some(self.require_current_provider_for_app(&app)?)
        } else {
            None
        };
        adapter.apply_takeover(self, &mut live_config, urls, provider.as_ref())?;
        adapter.write_takeover(self, &live_config, provider.as_ref())?;
        log::info!(
            "{} Live 配置已接管，代理地址: {}",
            app.as_str(),
            adapter.takeover_url(urls)
        );
        Ok(())
    }

    /// 接管指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    pub(super) async fn takeover_live_config_strict(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let urls = self.takeover_urls().await?;
        let adapter = live_adapter::require_live_adapter(app_type)?;
        let live_config = adapter.read_live(self)?;
        self.apply_takeover_strict(adapter, live_config, &urls)
    }

    /// 接管指定应用的 Live 配置（尽力而为：配置不存在/读取失败则跳过）
    pub(super) async fn takeover_live_config_best_effort(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let urls = self.takeover_urls().await?;
        let Some(adapter) = live_adapter::live_adapter(app_type) else {
            return Ok(());
        };
        let Ok(mut live_config) = adapter.read_live(self) else {
            return Ok(());
        };
        let strict = adapter.takeover_is_all_or_nothing();
        let provider = if !adapter.takeover_uses_provider() {
            None
        } else if strict {
            Some(self.require_current_provider_for_app(app_type)?)
        } else {
            self.get_current_provider_for_app(app_type).ok().flatten()
        };
        adapter.apply_takeover(self, &mut live_config, &urls, provider.as_ref())?;
        let written = adapter.write_takeover(self, &live_config, provider.as_ref());
        if strict {
            written?;
        }
        Ok(())
    }

    pub(super) async fn restore_live_config_for_app_inner(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let Some(adapter) = live_adapter::live_adapter(app_type) else {
            return Ok(());
        };
        let name = app_type.as_str();
        if let Ok(Some(backup)) = self.db.get_live_backup(name) {
            let config: Value = serde_json::from_str(&backup.original_config)
                .map_err(|e| format!("解析 {name} 备份失败: {e}"))?;
            adapter.write_live(self, &config)?;
            log::info!("{name} Live 配置已恢复");
        }
        Ok(())
    }

    /// 恢复原始 Live 配置
    pub(super) async fn restore_live_configs(&self) -> Result<(), String> {
        let mut errors = Vec::new();

        for app_type in live_adapter::live_adapters().map(|adapter| adapter.app()) {
            if let Err(e) = self
                .restore_live_config_for_app_with_fallback(&app_type)
                .await
            {
                errors.push(e);
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("；"))
        }
    }

    pub(super) async fn restore_live_config_for_app_with_fallback(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app(app_type.as_str()).await;
        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await
    }

    pub(crate) async fn restore_live_config_for_app_with_fallback_inner(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let app_type_str = app_type.as_str();

        // 1) 优先从 Live 备份恢复（这是"原始 Live"的唯一可靠来源）
        let backup = self
            .db
            .get_live_backup(app_type_str)
            .map_err(|e| format!("获取 {app_type_str} Live 备份失败: {e}"))?;
        if let Some(backup) = backup {
            let config: Value = serde_json::from_str(&backup.original_config)
                .map_err(|e| format!("解析 {app_type_str} 备份失败: {e}"))?;

            // 备份若是代理占位符（异常历史：上次 stop 失败导致 Live 留在了代理状态，
            // 下次接管时又被错误地备份成"原始 Live"），不能直接用 — 否则 stop 后
            // Live 永远卡在 127.0.0.1:15721。落到下面的 SSOT 兜底重建。
            if Self::live_has_proxy_placeholder_for_app(app_type, &config) {
                log::warn!(
                    "{app_type_str} 备份本身已是代理占位符（异常历史状态），跳过备份，改走 SSOT 重建 Live"
                );
            } else {
                self.write_live_config_for_app(app_type, &config)?;
                log::info!("{app_type_str} Live 配置已从备份恢复");
                return Ok(());
            }
        }

        // 2) 兜底：备份缺失，但 Live 仍包含接管占位符（异常退出/历史 bug 场景）
        if !self.detect_takeover_in_live_config_for_app(app_type) {
            return Ok(());
        }

        // 2.1) 优先从 SSOT（当前供应商）重建 Live（比"清理字段"更可用）
        match self.restore_live_from_ssot_for_app(app_type) {
            Ok(true) => {
                log::info!("{app_type_str} Live 配置已从 SSOT 恢复（无备份兜底）");
                return Ok(());
            }
            Ok(false) => {
                log::warn!(
                    "{app_type_str} Live 备份缺失，且无法从 SSOT 恢复，将尝试清理接管占位符"
                );
            }
            Err(e) => {
                log::error!(
                    "{app_type_str} Live 备份缺失，SSOT 恢复失败，将尝试清理接管占位符: {e}"
                );
            }
        }

        // 2.2) 最后兜底：尽力清理占位符与本地代理地址，避免长期卡在代理占位符状态
        self.cleanup_takeover_placeholders_in_live_for_app(app_type)?;
        log::info!("{app_type_str} Live 接管占位符已清理（无备份兜底）");
        Ok(())
    }

    pub(super) fn write_live_config_for_app(
        &self,
        app_type: &AppType,
        config: &Value,
    ) -> Result<(), String> {
        live_adapter::require_live_adapter(app_type)?.write_live(self, config)
    }
}

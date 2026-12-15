//! Per-app backup and live-config takeover.

use super::*;

/// A live-config token worth syncing into the provider: trimmed, non-empty and
/// not a takeover token. Every app's live-to-provider sync uses this rule.
fn usable_live_token(token: &str) -> Option<&str> {
    let token = token.trim();
    (!token.is_empty() && !is_proxy_token(token)).then_some(token)
}

/// Whether a provider env holds a non-empty value under `key` (the same test
/// the Claude adapter uses to pick the key and auth scheme).
fn env_has_value(env: &Map<String, Value>, key: &str) -> bool {
    env.get(key)
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty())
}

impl ProxyService {
    /// 为指定应用开启/关闭 Live 接管
    ///
    /// - 开启：自动启动代理服务，仅接管当前 app 的 Live 配置
    /// - 关闭：仅恢复当前 app 的 Live 配置；若无其它接管，则自动停止代理服务
    pub async fn set_takeover_for_app(&self, app_type: &str, enabled: bool) -> Result<(), String> {
        let app = AppType::from_str(app_type).map_err(|e| format!("无效的应用类型: {e}"))?;
        let app_type_str = app.as_str();
        // The lifecycle lock first (stop_with_restore takes them in this order):
        // concurrent takeovers then share one server, and a failed one can stop
        // the server it started without racing another app's takeover.
        let _lifecycle = self.lifecycle.lock().await;
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;

        if enabled {
            return self.enable_takeover_holding_locks(&app).await;
        }

        // 关闭接管：检查 enabled 状态
        let current_config = self
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;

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
        self.db
            .delete_live_backup(app_type_str)
            .await
            .map_err(|e| format!("删除 {app_type_str} Live 备份失败: {e}"))?;

        // 3) 设置 proxy_config.enabled = false
        self.db
            .set_takeover_enabled(app_type_str, false)
            .map_err(|e| format!("清除 {app_type_str} enabled 状态失败: {e}"))?;

        // 4) 清除该应用的健康状态（关闭代理时重置队列状态）
        self.db
            .clear_provider_health_for_app(app_type_str)
            .await
            .map_err(|e| format!("清除 {app_type_str} 健康状态失败: {e}"))?;

        // 5) 若无其它 app 的 enabled = true，停止代理服务
        let any_enabled = self
            .db
            .is_live_takeover_active()
            .await
            .map_err(|e| format!("检查接管状态失败: {e}"))?;

        if !any_enabled && self.is_running().await {
            // 此时没有任何 app 处于接管状态，停止服务即可
            let _ = self.stop_locked().await;
        }

        Ok(())
    }

    /// Take `app_type` over again at launch unless its takeover flag was turned
    /// off since launch read it. The flag is read under the lifecycle lock, so
    /// an app turned off (or a manual stop) while launch waited to retry the
    /// server stays off (CCS-223 follow-up). Returns whether it was taken over.
    pub(super) async fn restore_takeover_for_app(&self, app_type: &str) -> Result<bool, String> {
        let app = AppType::from_str(app_type).map_err(|e| format!("无效的应用类型: {e}"))?;
        let app_type_str = app.as_str();
        let _lifecycle = self.lifecycle.lock().await;
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;
        let config = self
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;
        if !config.enabled {
            return Ok(false);
        }
        self.enable_takeover_holding_locks(&app)
            .await
            .map(|()| true)
    }

    /// Enable `app`'s takeover, starting the server if it is not running and
    /// stopping it again if the takeover then fails and nothing else uses it.
    /// The caller holds the lifecycle lock and `app`'s switch lock.
    async fn enable_takeover_holding_locks(&self, app: &AppType) -> Result<(), String> {
        // 1) 代理服务未运行则自动启动
        let started_here = !self.is_running().await;
        if started_here {
            self.start_locked().await?;
        }
        let result = self.enable_takeover_locked(app).await;
        if result.is_err() && started_here && !self.proxy_used_besides(app).await {
            // This call started the server for nothing: stop it again.
            if let Err(e) = self.stop_locked().await {
                log::warn!("{} 接管失败后停止代理服务失败: {e}", app.as_str());
            }
        }
        result
    }

    /// Steps 2-7 of enabling `app`'s takeover; the caller holds the lifecycle
    /// lock and `app`'s switch lock, and the server is running.
    async fn enable_takeover_locked(&self, app: &AppType) -> Result<(), String> {
        let app_type_str = app.as_str();
        // 2) 已接管则直接返回（幂等）；但如果缺少备份或占位符残留，需要重建接管
        let current_config = self
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;

        let mut restore_existing_backup_before_takeover = false;
        if current_config.enabled {
            let has_backup = match self.db.get_live_backup(app_type_str).await {
                Ok(v) => v.is_some(),
                Err(e) => {
                    log::warn!("读取 {app_type_str} 备份失败（将继续重建接管）: {e}");
                    false
                }
            };
            let live_matches_current_proxy =
                match self.live_takeover_matches_current_proxy(app).await {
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
                self.refresh_active_target_from_current_provider(app).await;
                return Ok(());
            }
            restore_existing_backup_before_takeover = has_backup;

            log::warn!(
                "{app_type_str} 标记为已接管，但 backup={has_backup} live_matches_current_proxy={live_matches_current_proxy}，正在重新接管并补齐 Live"
            );
        }

        // 3) 备份 Live 配置（严格：目标 app 不存在则报错）
        if restore_existing_backup_before_takeover {
            self.restore_live_config_for_app_inner(app).await?;
        } else {
            self.backup_live_config_strict(app).await?;

            // 4) 同步 Live Token 到数据库（仅当前 app）
            if let Err(e) = self.sync_live_to_provider(app).await {
                let _ = self.db.delete_live_backup(app_type_str).await;
                return Err(e);
            }
        }

        // 5) 写入接管配置（仅当前 app）
        if let Err(e) = self.takeover_live_config_strict(app).await {
            log::error!("{app_type_str} 接管 Live 配置失败，尝试恢复: {e}");
            match self.restore_live_config_for_app_inner(app).await {
                Ok(()) => {
                    // 恢复成功才清理备份，避免失败场景下丢失唯一可回滚来源
                    let _ = self.db.delete_live_backup(app_type_str).await;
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
        self.db
            .set_takeover_enabled(app_type_str, true)
            .map_err(|e| format!("设置 {app_type_str} enabled 状态失败: {e}"))?;

        self.refresh_active_target_from_current_provider(app).await;

        // 7) Warn if the current provider is official (risk of account ban via proxy)
        if let Ok(Some(current_id)) = crate::settings::get_effective_current_provider(&self.db, app)
        {
            if let Ok(Some(provider)) = self.db.get_provider_by_id(&current_id, app_type_str) {
                if provider.category.as_deref() == Some("official")
                    && !crate::services::provider::official_provider_supports_proxy_takeover(
                        app, &provider,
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

        Ok(())
    }

    /// Whether the server is still needed after `app`'s takeover failed: another
    /// app has takeover on, or `app`'s live config was left pointing at the
    /// proxy. (The Claude Desktop route cannot be using a server the failed
    /// call started: it was stopped when the call began, and the lifecycle lock
    /// kept anyone else from starting it since.)
    async fn proxy_used_besides(&self, app: &AppType) -> bool {
        for other in TAKEOVER_APPS.iter().filter(|other| *other != app) {
            let enabled = self
                .db
                .get_proxy_config_for_app(other.as_str())
                .await
                .map(|config| config.enabled)
                .unwrap_or(true);
            if enabled {
                return true;
            }
        }
        self.detect_takeover_in_live_config_for_app(app)
    }

    /// Stop the server a failed change of `app_type` started, unless something
    /// uses it now (see [`Self::proxy_used_besides`]). Decided under the
    /// lifecycle lock, so a takeover enabled from the UI meanwhile keeps its
    /// server (CCS-223 follow-up). Returns whether it stopped.
    pub async fn stop_unless_used_besides(&self, app_type: &str) -> Result<bool, String> {
        let app = AppType::from_str(app_type).map_err(|e| format!("无效的应用类型: {e}"))?;
        let _lifecycle = self.lifecycle.lock().await;
        if !self.is_running().await || self.proxy_used_besides(&app).await {
            return Ok(false);
        }
        self.stop_locked().await.map(|()| true)
    }

    /// The per-install caller token that taken-over CLIs send to the proxy.
    pub fn caller_token(&self) -> Result<String, String> {
        crate::proxy::caller_auth::get_or_create_token(&self.db)
            .map_err(|e| format!("读取代理调用方 token 失败: {e}"))
    }

    /// Generate a new caller token (the old one is rejected from now on) and
    /// re-run takeover for every taken-over app so its live config carries the
    /// new token. Returns the new token.
    pub async fn rotate_caller_token(&self) -> Result<String, String> {
        let token = crate::proxy::caller_auth::rotate_token(&self.db)
            .map_err(|e| format!("轮换代理调用方 token 失败: {e}"))?;
        let mut errors = Vec::new();
        for app in TAKEOVER_APPS {
            let enabled = self
                .db
                .get_proxy_config_for_app(app.as_str())
                .await
                .map(|config| config.enabled)
                .unwrap_or(false);
            if !enabled {
                continue;
            }
            // The live file still has the old token, so this rebuilds the takeover.
            if let Err(e) = self.set_takeover_for_app(app.as_str(), true).await {
                log::error!("[{}] 轮换 token 后重写接管配置失败: {e}", app.as_str());
                errors.push(format!("{}: {e}", app.as_str()));
            }
        }
        if errors.is_empty() {
            Ok(token)
        } else {
            Err(format!(
                "调用方 token 已轮换，但以下应用的接管配置未更新: {}",
                errors.join("；")
            ))
        }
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
    pub fn disable_takeover_for_app_sync(&self, app_type: &AppType) -> Result<(), String> {
        let app_type_str = app_type.as_str();
        // 与热切换/手动切换共用同一把应用切换锁，避免它们在恢复与删除备份之间穿插。
        let _guard = futures::executor::block_on(self.switch_locks.lock_for_app(app_type_str));

        // 1) 恢复原始 Live 配置（备份 → SSOT → 清理占位符 三层兜底）
        futures::executor::block_on(self.restore_live_config_for_app_with_fallback_inner(app_type))
            .map_err(|e| format!("恢复 {app_type_str} Live 配置失败: {e}"))?;

        // 2) 删除该 app 的备份
        futures::executor::block_on(self.db.delete_live_backup(app_type_str))
            .map_err(|e| format!("删除 {app_type_str} Live 备份失败: {e}"))?;

        // 3) 设置 proxy_config.enabled = false
        self.db
            .set_takeover_enabled(app_type_str, false)
            .map_err(|e| format!("清除 {app_type_str} enabled 状态失败: {e}"))?;

        // 4) 清除该应用的健康状态
        futures::executor::block_on(self.db.clear_provider_health_for_app(app_type_str))
            .map_err(|e| format!("清除 {app_type_str} 健康状态失败: {e}"))?;

        Ok(())
    }

    /// 同步 Live 配置中的 Token 到数据库
    ///
    /// 在清空 Live Token 之前调用，确保数据库中的 Provider 配置有最新的 Token。
    /// 这样代理才能从数据库读取到正确的认证信息。
    pub(super) async fn sync_live_to_provider(&self, app_type: &AppType) -> Result<(), String> {
        let live_config = match app_type {
            AppType::Claude => self.read_claude_live()?,
            AppType::Codex => self.read_codex_live()?,
            AppType::Gemini => self.read_gemini_live()?,
            AppType::GrokBuild => self.read_grok_live()?,
            _ => return Err("该应用不支持代理功能".to_string()),
        };

        self.sync_live_config_to_provider(app_type, &live_config)
            .await
    }

    pub(super) async fn sync_live_config_to_provider(
        &self,
        app_type: &AppType,
        live_config: &Value,
    ) -> Result<(), String> {
        match app_type {
            AppType::Claude => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::Claude)
                        .map_err(|e| format!("获取 Claude 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "claude")
                    {
                        if let Some(env) = live_config.get("env").and_then(|v| v.as_object()) {
                            let token_pair = [
                                "ANTHROPIC_AUTH_TOKEN",
                                "ANTHROPIC_API_KEY",
                                "OPENROUTER_API_KEY",
                                "OPENAI_API_KEY",
                            ]
                            .into_iter()
                            // 取第一个值可用的 key：空值或占位符不能挡住后面的真实 key
                            .find_map(|key| {
                                env.get(key)
                                    .and_then(|v| v.as_str())
                                    .and_then(usable_live_token)
                                    .map(|token| (key, token))
                            });

                            if let Some((token_key, token)) = token_pair {
                                let env_obj = provider
                                    .settings_config
                                    .get_mut("env")
                                    .and_then(|v| v.as_object_mut());

                                match env_obj {
                                    Some(obj) => {
                                        if token_key == "ANTHROPIC_AUTH_TOKEN"
                                            || token_key == "ANTHROPIC_API_KEY"
                                        {
                                            // 只覆盖供应商在用（非空）的字段，空字段视同不存在：
                                            // 填进空的 ANTHROPIC_AUTH_TOKEN 会让代理改走 Bearer 鉴权
                                            let mut updated = false;
                                            if env_has_value(obj, "ANTHROPIC_AUTH_TOKEN") {
                                                obj.insert(
                                                    "ANTHROPIC_AUTH_TOKEN".to_string(),
                                                    json!(token),
                                                );
                                                updated = true;
                                            }
                                            if env_has_value(obj, "ANTHROPIC_API_KEY") {
                                                obj.insert(
                                                    "ANTHROPIC_API_KEY".to_string(),
                                                    json!(token),
                                                );
                                                updated = true;
                                            }
                                            if !updated {
                                                obj.insert(token_key.to_string(), json!(token));
                                            }
                                        } else {
                                            obj.insert(token_key.to_string(), json!(token));
                                        }
                                    }
                                    None => {
                                        // 至少写入一份可用的 Token
                                        if provider.settings_config.is_null() {
                                            provider.settings_config = json!({});
                                        }

                                        if let Some(root) = provider.settings_config.as_object_mut()
                                        {
                                            root.insert(
                                                "env".to_string(),
                                                json!({ token_key: token }),
                                            );
                                        } else {
                                            log::warn!(
                                                "Claude provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                            );
                                        }
                                    }
                                }

                                if let Err(e) = self.db.update_provider_settings_config(
                                    "claude",
                                    &provider_id,
                                    &provider.settings_config,
                                ) {
                                    log::warn!("同步 Claude Token 到数据库失败: {e}");
                                } else {
                                    log::info!(
                                        "已同步 Claude Token 到数据库 (provider: {provider_id})"
                                    );
                                }
                            }
                        }
                    }
                }
            }
            AppType::Codex => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::Codex)
                        .map_err(|e| format!("获取 Codex 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "codex")
                    {
                        // The built-in official row is a routing capability, not
                        // a credential store. Its auth must remain empty even
                        // when the live Codex login uses OPENAI_API_KEY mode.
                        if crate::proxy::providers::is_codex_official_provider(&provider) {
                            return Ok(());
                        }
                        if let Some(token) = live_config
                            .get("auth")
                            .and_then(|v| v.get("OPENAI_API_KEY"))
                            .and_then(|v| v.as_str())
                            .and_then(usable_live_token)
                        {
                            if let Some(auth_obj) = provider
                                .settings_config
                                .get_mut("auth")
                                .and_then(|v| v.as_object_mut())
                            {
                                auth_obj.insert("OPENAI_API_KEY".to_string(), json!(token));
                            } else {
                                if provider.settings_config.is_null() {
                                    provider.settings_config = json!({});
                                }

                                if let Some(root) = provider.settings_config.as_object_mut() {
                                    root.insert(
                                        "auth".to_string(),
                                        json!({ "OPENAI_API_KEY": token }),
                                    );
                                } else {
                                    log::warn!(
                                        "Codex provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                    );
                                }
                            }

                            if let Err(e) = self.db.update_provider_settings_config(
                                "codex",
                                &provider_id,
                                &provider.settings_config,
                            ) {
                                log::warn!("同步 Codex Token 到数据库失败: {e}");
                            } else {
                                log::info!("已同步 Codex Token 到数据库 (provider: {provider_id})");
                            }
                        }
                    }
                }
            }
            AppType::Gemini => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::Gemini)
                        .map_err(|e| format!("获取 Gemini 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "gemini")
                    {
                        if let Some(token) = live_config
                            .get("env")
                            .and_then(|v| v.get("GEMINI_API_KEY"))
                            .and_then(|v| v.as_str())
                            .and_then(usable_live_token)
                        {
                            if let Some(env_obj) = provider
                                .settings_config
                                .get_mut("env")
                                .and_then(|v| v.as_object_mut())
                            {
                                env_obj.insert("GEMINI_API_KEY".to_string(), json!(token));
                            } else {
                                if provider.settings_config.is_null() {
                                    provider.settings_config = json!({});
                                }

                                if let Some(root) = provider.settings_config.as_object_mut() {
                                    root.insert(
                                        "env".to_string(),
                                        json!({ "GEMINI_API_KEY": token }),
                                    );
                                } else {
                                    log::warn!(
                                        "Gemini provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                    );
                                }
                            }

                            if let Err(e) = self.db.update_provider_settings_config(
                                "gemini",
                                &provider_id,
                                &provider.settings_config,
                            ) {
                                log::warn!("同步 Gemini Token 到数据库失败: {e}");
                            } else {
                                log::info!(
                                    "已同步 Gemini Token 到数据库 (provider: {provider_id})"
                                );
                            }
                        }
                    }
                }
            }
            AppType::GrokBuild => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::GrokBuild)
                        .map_err(|e| format!("获取 Grok Build 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "grokbuild")
                    {
                        let live_config_toml = live_config
                            .get("config")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if let Some(token) =
                            crate::grok_config::extract_inline_api_key(live_config_toml)
                        {
                            if let Some(token) = usable_live_token(&token) {
                                if let Some(provider_config) = provider
                                    .settings_config
                                    .get("config")
                                    .and_then(Value::as_str)
                                {
                                    let updated =
                                        crate::grok_config::update_api_key(provider_config, token)
                                            .map_err(|e| {
                                                format!("更新 Grok Build API Key 失败: {e}")
                                            })?;
                                    provider.settings_config["config"] = json!(updated);
                                    self.db
                                        .update_provider_settings_config(
                                            "grokbuild",
                                            &provider_id,
                                            &provider.settings_config,
                                        )
                                        .map_err(|e| {
                                            format!("同步 Grok Build Token 到数据库失败: {e}")
                                        })?;
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// 备份指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    pub(super) async fn backup_live_config_strict(&self, app_type: &AppType) -> Result<(), String> {
        let (app_type_str, mut config) = match app_type {
            AppType::Claude => ("claude", self.read_claude_live()?),
            AppType::Codex => ("codex", self.read_codex_live()?),
            AppType::Gemini => ("gemini", self.read_gemini_live_with_raw()?),
            AppType::GrokBuild => ("grokbuild", self.read_grok_live()?),
            _ => return Err("该应用不支持代理功能".to_string()),
        };

        // 跳过已被代理接管的 Live：避免把代理占位符当作"原始 Live"存进备份槽。
        // 否则在异常历史状态下（Live 已是占位符）再次备份，会用代理配置覆盖一个原本
        // 正常的备份；之后 stop 恢复时会把代理占位符写回 Live，永久卡在代理地址上。
        if Self::live_has_proxy_placeholder_for_app(app_type, &config) {
            log::warn!(
                "{app_type_str} Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live"
            );
            return Ok(());
        }

        // Record which .env variables the provider config set, so a rebuild
        // after a common config edit or an import still drops the ones the new
        // config lacks (CCS-222 follow-up). Without the record a rebuild falls
        // back to the current provider's variables.
        if matches!(app_type, AppType::Gemini) {
            match self.current_gemini_provider_env() {
                Ok(env) => {
                    config[super::live_io::GEMINI_PROVIDER_ENV_KEYS] =
                        super::live_io::provider_env_keys_json(&env);
                }
                Err(e) => log::warn!("Gemini 备份未记录供应商变量: {e}"),
            }
        }

        let json_str = serde_json::to_string(&config)
            .map_err(|e| format!("序列化 {app_type_str} 配置失败: {e}"))?;
        self.db
            .save_live_backup(app_type_str, &json_str)
            .await
            .map_err(|e| format!("备份 {app_type_str} 配置失败: {e}"))?;

        Ok(())
    }

    /// 构造写入 Live 的代理地址（处理 0.0.0.0 / IPv6 等特殊情况）
    pub(super) async fn build_proxy_urls(&self) -> Result<(String, String), String> {
        let config = self
            .db
            .get_proxy_config()
            .await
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

    /// 接管指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    ///
    /// 代理服务器的路由已经根据 API 端点自动区分应用类型（`/v1/messages` → Claude，
    /// `/v1/responses` 等 → Codex，`/v1beta/*` → Gemini），Grok Build 使用独立的
    /// `/grokbuild/v1` 前缀。
    pub(super) async fn takeover_live_config_strict(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));

        match app_type {
            AppType::Claude => {
                let mut live_config = self.read_claude_live()?;
                let claude_provider = self.require_current_provider_for_app(&AppType::Claude)?;
                let claude_provider =
                    self.claude_provider_with_effective_settings(&claude_provider)?;
                Self::apply_claude_takeover_fields_for_provider(
                    &mut live_config,
                    &proxy_url,
                    &claude_provider,
                );
                self.write_claude_live(&live_config)?;
                log::info!("Claude Live 配置已接管，代理地址: {proxy_url}");
            }
            AppType::Codex => {
                // Read-modify-write of config.toml, shared with MCP sync (CCS-251).
                let _guard =
                    crate::config::lock_config_file(&crate::codex_config::get_codex_config_path());
                let mut live_config = self.read_codex_live()?;
                let codex_provider = self.require_current_provider_for_app(&AppType::Codex)?;
                Self::apply_codex_takeover_fields_for_provider(
                    &mut live_config,
                    &proxy_codex_base_url,
                    &codex_provider,
                )?;

                self.write_codex_takeover_live_for_provider(&live_config, Some(&codex_provider))?;
                log::info!("Codex Live 配置已接管，代理地址: {proxy_codex_base_url}");
            }
            AppType::Gemini => {
                // Only the two takeover lines change; comments, blank lines,
                // order and `export` prefixes stay (CCS-222).
                self.write_gemini_takeover_live(&proxy_url)?;
                log::info!("Gemini Live 配置已接管，代理地址: {proxy_url}");
            }
            AppType::GrokBuild => {
                // Read-modify-write of config.toml, shared with MCP sync (CCS-251).
                let _guard =
                    crate::config::lock_config_file(&crate::grok_config::get_grok_config_path());
                let mut live_config = self.read_grok_live()?;
                Self::apply_grok_takeover_fields(&mut live_config, &proxy_grok_base_url)?;
                self.write_grok_live(&live_config)?;
                log::info!("Grok Build Live 配置已接管，代理地址: {proxy_grok_base_url}");
            }
            _ => return Err("该应用不支持代理功能".to_string()),
        }

        Ok(())
    }
}

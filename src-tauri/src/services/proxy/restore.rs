//! Live-config restore, placeholder cleanup and crash detection/recovery.

use super::*;

impl ProxyService {
    pub(super) async fn restore_live_config_for_app_inner(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        match app_type {
            AppType::Claude => {
                if let Ok(Some(backup)) = self.db.get_live_backup("claude").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Claude 备份失败: {e}"))?;
                    let config = self.capture_live_edits(app_type, &config);
                    self.write_claude_live(&config)?;
                    log::info!("Claude Live 配置已恢复");
                }
            }
            AppType::Codex => {
                if let Ok(Some(backup)) = self.db.get_live_backup("codex").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Codex 备份失败: {e}"))?;
                    // capture_live_edits reads config.toml: hold its lock
                    // through the write, as MCP sync does (CCS-251).
                    let _guard = crate::config::lock_config_file(
                        &crate::codex_config::get_codex_config_path(),
                    );
                    let config = self.capture_live_edits(app_type, &config);
                    self.write_codex_live(&config)?;
                    log::info!("Codex Live 配置已恢复");
                }
            }
            AppType::Gemini => {
                if let Ok(Some(backup)) = self.db.get_live_backup("gemini").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Gemini 备份失败: {e}"))?;
                    self.restore_gemini_live(&config)?;
                    log::info!("Gemini Live 配置已恢复");
                }
            }
            AppType::GrokBuild => {
                if let Ok(Some(backup)) = self.db.get_live_backup("grokbuild").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Grok Build 备份失败: {e}"))?;
                    self.write_grok_live(&config)?;
                    log::info!("Grok Build Live 配置已恢复");
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// Tear down one app's takeover under that app's switch lock: restore the live
    /// config, delete the app's backup and (with [`TeardownMode::ClearEnabled`]) clear
    /// its takeover flag. A hot switch or manual switch for the same app therefore sees
    /// either "proxy live + backup" or "restored live, no backup", never a mix.
    pub(super) async fn teardown_app(
        &self,
        app_type: &AppType,
        mode: TeardownMode,
    ) -> Result<(), String> {
        let app_type_str = app_type.as_str();
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;
        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await?;
        self.db
            .delete_live_backup(app_type_str)
            .await
            .map_err(|e| format!("删除 {app_type_str} Live 备份失败: {e}"))?;
        if mode == TeardownMode::ClearEnabled {
            let enabled = self
                .db
                .get_proxy_config_for_app(app_type_str)
                .await
                .map(|config| config.enabled)
                .unwrap_or(true);
            if enabled {
                self.db
                    .set_takeover_enabled(app_type_str, false)
                    .map_err(|e| format!("清除 {app_type_str} enabled 状态失败: {e}"))?;
            }
        }
        Ok(())
    }

    /// [`Self::teardown_app`] for every takeover-capable app. Continues past failures
    /// (an app that failed keeps its backup and flag) and returns an error naming the
    /// apps that could not be torn down.
    pub(super) async fn teardown_all_apps(&self, mode: TeardownMode) -> Result<(), String> {
        let mut errors = Vec::new();
        for app_type in TAKEOVER_APPS {
            if let Err(e) = self.teardown_app(&app_type, mode).await {
                log::error!("[{}] 恢复 Live 接管失败: {e}", app_type.as_str());
                errors.push(format!("{}: {e}", app_type.as_str()));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("以下应用恢复 Live 配置失败: {}", errors.join("；")))
        }
    }

    #[cfg(test)]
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
            .await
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
                // 保留接管期间 CLI 写入 live 的改动（插件、hook、权限、项目信任等）。
                let config = self.capture_live_edits(app_type, &config);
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

    /// 接管产物（占位符或指向本地代理的地址）是否出现在配置里。
    pub(super) fn has_takeover_artifacts(app_type: &AppType, config: &Value) -> bool {
        if Self::live_has_proxy_placeholder_for_app(app_type, config) {
            return true;
        }
        match app_type {
            AppType::Claude => config
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
                .and_then(Value::as_str)
                .is_some_and(Self::is_local_proxy_url),
            AppType::Codex => config
                .get("config")
                .and_then(Value::as_str)
                .is_some_and(|text| {
                    Self::codex_config_has_base_url_matching(text, Self::is_local_proxy_url)
                }),
            _ => false,
        }
    }

    /// 把接管期间 CLI 自己写进 live 配置的改动合并进 `snapshot`（备份 / 恢复源）。
    ///
    /// 接管管理的键（端点、占位 token、模型覆盖等）取快照值，其余以 live 为准。
    /// 仅对 Claude / Codex 生效，且只在 live 确实处于接管状态时合并；任何读取或
    /// 解析失败、或合并结果会把接管产物带进快照时，原样返回 `snapshot`。
    /// 调用方必须持有该 app 的切换锁。
    pub(super) fn capture_live_edits(&self, app_type: &AppType, snapshot: &Value) -> Value {
        let live = match app_type {
            AppType::Claude => self.read_claude_live(),
            AppType::Codex => self.read_codex_live(),
            _ => return snapshot.clone(),
        };
        let Ok(live) = live else {
            return snapshot.clone();
        };
        if !Self::live_has_proxy_placeholder_for_app(app_type, &live) {
            return snapshot.clone();
        }

        let merged = match app_type {
            AppType::Claude => Ok(merge_claude_live_edits(snapshot, &live)),
            AppType::Codex => merge_codex_live_edits(snapshot, &live),
            _ => return snapshot.clone(),
        };
        match merged {
            Ok(merged)
                if !Self::has_takeover_artifacts(app_type, &merged)
                    || Self::has_takeover_artifacts(app_type, snapshot) =>
            {
                merged
            }
            Ok(_) => {
                log::warn!(
                    "{} 合并 live 改动后仍含接管占位符，放弃合并，按备份恢复",
                    app_type.as_str()
                );
                snapshot.clone()
            }
            Err(e) => {
                log::warn!("{} 合并 live 改动失败，按备份恢复: {e}", app_type.as_str());
                snapshot.clone()
            }
        }
    }

    /// 热切换前：把 live 里的应用内改动回填给切出的供应商（或通用配置片段），
    /// 行为与非代理模式下的普通切换一致。返回是否发生了回填。
    /// 热切换前：把 live 里的应用内改动构建为切出供应商的回填行（通用配置片段
    /// 立即同步，与普通切换一致）。回填行不在这里落库：调用方在切换提交成功后
    /// 保存（CCS-019 顺序），失败回滚前保存，使回滚重建的 live 仍保留这些改动。
    pub(super) fn capture_live_edits_into_outgoing_provider(
        &self,
        app_type: &AppType,
        outgoing_provider_id: &str,
        backup: &LiveBackup,
    ) -> Option<Provider> {
        if !matches!(app_type, AppType::Claude | AppType::Codex) {
            return None;
        }
        let snapshot = serde_json::from_str::<Value>(&backup.original_config).ok()?;
        if Self::live_has_proxy_placeholder_for_app(app_type, &snapshot) {
            return None;
        }
        let restored = self.capture_live_edits(app_type, &snapshot);
        if restored == snapshot {
            return None;
        }
        let outgoing = self
            .db
            .get_provider_by_id(outgoing_provider_id, app_type.as_str())
            .ok()
            .flatten()?;

        let mut result = crate::services::SwitchResult::default();
        let backfill = crate::services::ProviderService::build_outgoing_backfill_from_live(
            self.db.as_ref(),
            app_type,
            outgoing,
            restored,
            &mut result,
        );
        for warning in result.warnings {
            log::warn!("{} 热切换回填 live 改动: {warning}", app_type.as_str());
        }
        Some(backfill)
    }

    pub(super) fn save_hot_switch_backfill(&self, app_type: &AppType, backfill: Option<&Provider>) {
        if let Some(provider) = backfill {
            if let Err(e) = self.db.save_provider(app_type.as_str(), provider) {
                log::warn!("{} 热切换回填 {} 失败: {e}", app_type.as_str(), provider.id);
            }
        }
    }

    pub(super) fn write_live_config_for_app(
        &self,
        app_type: &AppType,
        config: &Value,
    ) -> Result<(), String> {
        match app_type {
            AppType::Claude => self.write_claude_live(config),
            AppType::Codex => self.write_codex_live(config),
            AppType::Gemini => self.restore_gemini_live(config),
            AppType::GrokBuild => self.write_grok_live(config),
            _ => Err("该应用不支持代理功能".to_string()),
        }
    }

    pub fn detect_takeover_in_live_config_for_app(&self, app_type: &AppType) -> bool {
        match app_type {
            AppType::Claude => match self.read_claude_live() {
                Ok(config) => Self::is_claude_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::Codex => match self.read_codex_live() {
                Ok(config) => Self::is_codex_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::Gemini => match self.read_gemini_live() {
                Ok(config) => Self::is_gemini_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::GrokBuild => match self.read_grok_live() {
                Ok(config) => Self::is_grok_live_taken_over(&config),
                Err(_) => false,
            },
            _ => false,
        }
    }

    /// 当 Live 备份缺失时，尝试用 SSOT（当前供应商）写回 Live，以解除占位符接管。
    ///
    /// 返回值：
    /// - Ok(true)：已成功写回
    /// - Ok(false)：缺少当前供应商/供应商不存在/供应商本身含占位符，无法写回
    pub(super) fn restore_live_from_ssot_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<bool, String> {
        let current_id = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| format!("获取 {app_type:?} 当前供应商失败: {e}"))?;

        let Some(current_id) = current_id else {
            return Ok(false);
        };

        let providers = self
            .db
            .get_all_providers(app_type.as_str())
            .map_err(|e| format!("读取 {app_type:?} 供应商列表失败: {e}"))?;

        let Some(provider) = providers.get(&current_id) else {
            return Ok(false);
        };

        // 供应商配置本身含接管占位符时不可写回（历史异常：接管期间 Live 被
        // 误导入成了供应商）。写回只会把占位符固化进 Live；返回 Ok(false)
        // 让调用方落到"清理占位符"兜底。
        if Self::live_has_proxy_placeholder_for_app(app_type, &provider.settings_config) {
            log::warn!(
                "{app_type:?} 当前供应商配置含代理接管占位符（疑似接管期间被导入的残留），跳过 SSOT 写回，改走占位符清理"
            );
            return Ok(false);
        }

        write_live_with_common_config(self.db.as_ref(), app_type, provider)
            .map_err(|e| format!("写入 {app_type:?} Live 配置失败: {e}"))?;

        Ok(true)
    }

    pub(super) fn cleanup_takeover_placeholders_in_live_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        match app_type {
            AppType::Claude => self.cleanup_claude_takeover_placeholders_in_live(),
            AppType::Codex => self.cleanup_codex_takeover_placeholders_in_live(),
            AppType::Gemini => self.cleanup_gemini_takeover_placeholders_in_live(),
            AppType::GrokBuild => self.cleanup_grok_takeover_placeholders_in_live(),
            _ => Ok(()),
        }
    }

    pub(super) fn is_local_proxy_url(url: &str) -> bool {
        let url = url.trim();
        if !url.starts_with("http://") {
            return false;
        }
        let rest = &url["http://".len()..];
        rest.starts_with("127.0.0.1")
            || rest.starts_with("localhost")
            || rest.starts_with("0.0.0.0")
            || rest.starts_with("[::1]")
            || rest.starts_with("[::]")
            || rest.starts_with("::1")
            || rest.starts_with("::")
    }

    pub(super) fn proxy_urls_match(actual: &str, expected: &str) -> bool {
        actual.trim().trim_end_matches('/') == expected.trim().trim_end_matches('/')
    }

    pub(super) fn codex_config_has_base_url_matching(
        config_text: &str,
        predicate: impl Fn(&str) -> bool,
    ) -> bool {
        let Ok(doc) = toml::from_str::<toml::Value>(config_text) else {
            return false;
        };

        let active_provider = doc
            .get("model_provider")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|id| !id.is_empty());

        if let Some(provider_id) = active_provider {
            if doc
                .get("model_providers")
                .and_then(|value| value.get(provider_id))
                .and_then(|value| value.get("base_url"))
                .and_then(|value| value.as_str())
                .is_some_and(&predicate)
            {
                return true;
            }
        }

        doc.get("base_url")
            .and_then(|value| value.as_str())
            .is_some_and(predicate)
    }

    pub(super) async fn live_takeover_matches_current_proxy(
        &self,
        app_type: &AppType,
    ) -> Result<bool, String> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
        let caller_token = self.proxy_caller_token();
        // 迁移：旧版接管写入的是共享裸占位符 PROXY_MANAGED，不含当前 token 的 live
        // 视为未完成接管，set_takeover_for_app 会重写接管配置写入 token。
        let carries_token = |config: &Value| config.to_string().contains(&caller_token);

        let matches = match app_type {
            AppType::Claude => {
                let config = self.read_claude_live()?;
                let base_url_matches = config
                    .get("env")
                    .and_then(|value| value.get("ANTHROPIC_BASE_URL"))
                    .and_then(|value| value.as_str())
                    .is_some_and(|url| Self::proxy_urls_match(url, &proxy_url));
                Self::is_claude_live_taken_over(&config)
                    && base_url_matches
                    && carries_token(&config)
            }
            AppType::Codex => {
                let config = self.read_codex_live()?;
                let base_url_matches = config
                    .get("config")
                    .and_then(|value| value.as_str())
                    .is_some_and(|config_text| {
                        Self::codex_config_has_base_url_matching(config_text, |url| {
                            Self::proxy_urls_match(url, &proxy_codex_base_url)
                        })
                    });
                Self::is_codex_live_taken_over(&config)
                    && base_url_matches
                    && carries_token(&config)
            }
            AppType::Gemini => {
                let config = self.read_gemini_live()?;
                let base_url_matches = config
                    .get("env")
                    .and_then(|value| value.get("GOOGLE_GEMINI_BASE_URL"))
                    .and_then(|value| value.as_str())
                    .is_some_and(|url| Self::proxy_urls_match(url, &proxy_url));
                Self::is_gemini_live_taken_over(&config)
                    && base_url_matches
                    && carries_token(&config)
            }
            AppType::GrokBuild => {
                let config = self.read_grok_live()?;
                let base_url_matches =
                    config
                        .get("config")
                        .and_then(Value::as_str)
                        .is_some_and(|config_toml| {
                            crate::grok_config::base_url_matches(config_toml, |url| {
                                Self::proxy_urls_match(url, &proxy_grok_base_url)
                            })
                        });
                Self::is_grok_live_taken_over(&config) && base_url_matches && carries_token(&config)
            }
            _ => false,
        };
        Ok(matches)
    }

    pub(super) fn cleanup_claude_takeover_placeholders_in_live(&self) -> Result<(), String> {
        let mut config = self.read_claude_live()?;

        let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) else {
            return Ok(());
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env
                .get(key)
                .and_then(|v| v.as_str())
                .is_some_and(is_proxy_token)
            {
                env.remove(key);
            }
        }

        if env
            .get("ANTHROPIC_BASE_URL")
            .and_then(|v| v.as_str())
            .map(Self::is_local_proxy_url)
            .unwrap_or(false)
        {
            env.remove("ANTHROPIC_BASE_URL");
        }

        self.write_claude_live(&config)?;
        Ok(())
    }

    pub(super) fn cleanup_codex_takeover_placeholders_in_live(&self) -> Result<(), String> {
        // Read-modify-write of config.toml, shared with MCP sync (CCS-251).
        let _guard = crate::config::lock_config_file(&crate::codex_config::get_codex_config_path());
        let mut config = self.read_codex_live()?;

        if let Some(auth) = config.get_mut("auth").and_then(|v| v.as_object_mut()) {
            if auth
                .get("OPENAI_API_KEY")
                .and_then(|v| v.as_str())
                .is_some_and(is_proxy_token)
            {
                auth.remove("OPENAI_API_KEY");
            }
        }

        if let Some(cfg_str) = config.get("config").and_then(|v| v.as_str()) {
            let updated = Self::remove_local_toml_base_url(cfg_str);
            let updated =
                crate::codex_config::remove_codex_experimental_bearer_token_if(&updated, |token| {
                    is_proxy_token(token)
                })
                .map_err(|e| format!("清理 Codex 接管占位符失败: {e}"))?;
            let updated = crate::codex_config::remove_codex_official_proxy_route(&updated)
                .map_err(|e| format!("清理 Codex 官方接管路由失败: {e}"))?;
            config["config"] = json!(updated);
        }

        self.write_codex_live(&config)?;
        Ok(())
    }

    /// Remove local proxy base_url from TOML（委托给 codex_config 共享实现）
    pub(super) fn remove_local_toml_base_url(toml_str: &str) -> String {
        crate::codex_config::remove_codex_toml_base_url_if(toml_str, Self::is_local_proxy_url)
    }

    pub(super) fn cleanup_gemini_takeover_placeholders_in_live(&self) -> Result<(), String> {
        let mut config = self.read_gemini_live()?;

        let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) else {
            return Ok(());
        };

        if env
            .get("GEMINI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
        {
            env.remove("GEMINI_API_KEY");
        }

        if env
            .get("GOOGLE_GEMINI_BASE_URL")
            .and_then(|v| v.as_str())
            .map(Self::is_local_proxy_url)
            .unwrap_or(false)
        {
            env.remove("GOOGLE_GEMINI_BASE_URL");
        }

        self.write_gemini_live(&config)?;
        Ok(())
    }

    pub(super) fn cleanup_grok_takeover_placeholders_in_live(&self) -> Result<(), String> {
        // Read-modify-write of config.toml, shared with MCP sync (CCS-251).
        let _guard = crate::config::lock_config_file(&crate::grok_config::get_grok_config_path());
        let config = self.read_grok_live()?;
        let Some(config_toml) = config.get("config").and_then(Value::as_str) else {
            return Ok(());
        };
        if !crate::grok_config::has_proxy_placeholder(config_toml, PROXY_TOKEN_PLACEHOLDER) {
            return Ok(());
        }

        // A valid provider snapshot should normally restore before this fallback.
        // Clearing the token prevents a stale local route from looking usable.
        let updated = crate::grok_config::update_api_key(config_toml, "")
            .map_err(|e| format!("清理 Grok Build 接管占位符失败: {e}"))?;
        crate::config::write_secret_text_file(&crate::grok_config::get_grok_config_path(), &updated)
            .map_err(|e| format!("写入 Grok Build 配置失败: {e}"))
    }

    /// 从异常退出中恢复（启动时调用）
    ///
    /// 检测到 Live 备份残留时调用此方法。
    /// 会恢复 Live 配置并删除备份。
    pub async fn recover_from_crash(&self) -> Result<(), String> {
        // 逐个应用恢复 Live 配置并删除其备份；失败的应用保留备份，下次启动再试。
        self.teardown_all_apps(TeardownMode::KeepEnabled).await?;

        log::info!("已从异常退出中恢复 Live 配置");
        Ok(())
    }

    /// 检测 Live 配置是否处于"被接管"的残留状态
    ///
    /// 用于兜底处理：当数据库备份缺失但 Live 文件已经写成代理占位符时，
    /// 启动流程可以据此触发恢复逻辑。
    pub fn detect_takeover_in_live_configs(&self) -> bool {
        if let Ok(config) = self.read_claude_live() {
            if Self::is_claude_live_taken_over(&config) {
                return true;
            }
        }

        if let Ok(config) = self.read_codex_live() {
            if Self::is_codex_live_taken_over(&config) {
                return true;
            }
        }

        if let Ok(config) = self.read_gemini_live() {
            if Self::is_gemini_live_taken_over(&config) {
                return true;
            }
        }

        if let Ok(config) = self.read_grok_live() {
            if Self::is_grok_live_taken_over(&config) {
                return true;
            }
        }

        false
    }

    pub(super) fn is_claude_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env
                .get(key)
                .and_then(|v| v.as_str())
                .is_some_and(is_proxy_token)
            {
                return true;
            }
        }

        false
    }

    pub(super) fn codex_live_has_proxy_placeholder(config: &Value) -> bool {
        if config
            .get("auth")
            .and_then(|v| v.as_object())
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
        {
            return true;
        }

        config
            .get("config")
            .and_then(|v| v.as_str())
            .and_then(crate::codex_config::extract_codex_experimental_bearer_token)
            .as_deref()
            .is_some_and(is_proxy_token)
    }

    pub(super) fn is_codex_live_taken_over(config: &Value) -> bool {
        Self::codex_live_has_proxy_placeholder(config)
            || config
                .get("config")
                .and_then(|v| v.as_str())
                .is_some_and(crate::codex_config::codex_config_has_official_proxy_route)
    }

    pub(super) fn is_gemini_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };
        env.get("GEMINI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_proxy_token)
    }

    pub(super) fn is_grok_live_taken_over(config: &Value) -> bool {
        config
            .get("config")
            .and_then(Value::as_str)
            .is_some_and(|config_toml| {
                crate::grok_config::has_proxy_placeholder(config_toml, PROXY_TOKEN_PLACEHOLDER)
            })
    }

    /// 判断给定的 Live/备份配置是否已被代理接管（包含占位符）
    ///
    /// 用途：检测"备份里存的其实是代理配置"这种异常历史状态。
    /// 如果发现，备份不可信，备份路径不能写入（否则会把代理配置固化进备份槽），
    /// 恢复路径不能读取（否则会把代理占位符原样写回 Live，永久卡在代理地址）。
    /// 两种情况下都应该走 SSOT 兜底重建 Live。
    pub(super) fn live_has_proxy_placeholder_for_app(app_type: &AppType, config: &Value) -> bool {
        match app_type {
            AppType::Claude => Self::is_claude_live_taken_over(config),
            AppType::Codex => Self::is_codex_live_taken_over(config),
            AppType::Gemini => Self::is_gemini_live_taken_over(config),
            AppType::GrokBuild => Self::is_grok_live_taken_over(config),
            _ => false,
        }
    }
}

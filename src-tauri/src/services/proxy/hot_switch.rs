//! Provider hot switch and live backup synchronisation while the proxy is active.

use super::*;

impl ProxyService {
    pub async fn sync_claude_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        let effective_provider = self.claude_provider_with_effective_settings(provider)?;
        let mut effective_settings = effective_provider.settings_config.clone();
        let (proxy_url, _) = self.build_proxy_urls().await?;

        Self::apply_claude_takeover_fields_for_provider(
            &mut effective_settings,
            &proxy_url,
            &effective_provider,
        );
        self.write_claude_live(&effective_settings)?;
        Ok(())
    }

    /// Rewrite Codex's live config for `provider` behind the proxy, keeping the
    /// MCP servers of the live config.toml. That file is shared with MCP sync,
    /// so its lock is held from the read through the write, with no await in
    /// between: an MCP toggle meanwhile is not undone (CCS-251 follow-up).
    pub async fn sync_codex_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        let (_, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let mut effective_settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::Codex,
            provider,
        )
        .map_err(|e| format!("构建 codex 有效配置失败: {e}"))?;

        let _guard = crate::config::lock_config_file(&crate::codex_config::get_codex_config_path());
        if let Ok(existing_live) = self.read_codex_live() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                &existing_live,
            )?;
        }
        Self::apply_codex_takeover_fields_for_provider(
            &mut effective_settings,
            &proxy_codex_base_url,
            provider,
        )?;

        self.write_codex_takeover_live_for_provider(&effective_settings, Some(provider))?;
        Ok(())
    }

    /// [`Self::sync_codex_live_from_provider_while_proxy_active`] for Grok
    /// Build, whose config.toml MCP sync shares too (CCS-251 follow-up).
    pub async fn sync_grok_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        let (proxy_url, _) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
        let mut effective_settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::GrokBuild,
            provider,
        )
        .map_err(|e| format!("构建 Grok Build 有效配置失败: {e}"))?;

        let _guard = crate::config::lock_config_file(&crate::grok_config::get_grok_config_path());
        if let Ok(existing_live) = self.read_grok_live() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                &existing_live,
            )?;
        }
        Self::apply_grok_takeover_fields(&mut effective_settings, &proxy_grok_base_url)?;
        self.write_grok_live(&effective_settings)
    }

    pub(super) fn get_current_provider_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<Option<Provider>, String> {
        let Some(current_id) = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| format!("获取 {app_type:?} 当前供应商失败: {e}"))?
        else {
            return Ok(None);
        };

        self.db
            .get_provider_by_id(&current_id, app_type.as_str())
            .map_err(|e| format!("读取 {app_type:?} 当前供应商失败: {e}"))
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

    pub(super) async fn rollback_hot_switch_preparation(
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

    pub(super) fn require_current_provider_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<Provider, String> {
        self.get_current_provider_for_app(app_type)?
            .ok_or_else(|| format!("{app_type:?} 当前供应商不存在，无法接管 Live 配置"))
    }

    /// 从供应商配置更新 Live 备份（用于代理模式下的热切换）
    ///
    /// 与 backup_live_config_strict() 不同，此方法从供应商的 settings_config 生成备份，
    /// 而不是从 Live 文件读取（因为 Live 文件已被代理接管）。
    pub async fn update_live_backup_from_provider(
        &self,
        app_type: &str,
        provider: &Provider,
    ) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.update_live_backup_from_provider_inner(app_type, provider)
            .await
    }

    /// 仅供已持有 per-app 切换锁的调用方使用。
    pub(crate) async fn update_live_backup_from_provider_inner(
        &self,
        app_type: &str,
        provider: &Provider,
    ) -> Result<(), String> {
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("未知的应用类型: {app_type}"))?;
        let mut effective_settings =
            build_effective_settings_with_common_config(self.db.as_ref(), &app_type_enum, provider)
                .map_err(|e| format!("构建 {app_type} 有效配置失败: {e}"))?;

        if matches!(app_type_enum, AppType::Codex) {
            let existing_backup_value = self
                .db
                .get_live_backup(app_type)
                .await
                .map_err(|e| format!("读取 {app_type} 现有备份失败: {e}"))?
                .map(|backup| {
                    serde_json::from_str::<Value>(&backup.original_config)
                        .map_err(|e| format!("解析 {app_type} 现有备份失败: {e}"))
                })
                .transpose()?;
            // A stale takeover marker can survive without its DB backup (for
            // example after a partial cleanup). In that abnormal state the live
            // auth file is still the only copy of the user's login, so use it as
            // the preservation source instead of replacing it with the empty
            // official seed snapshot.
            let existing_backup_value =
                existing_backup_value.or_else(|| self.read_codex_live().ok());

            if let Some(existing_value) = existing_backup_value.as_ref() {
                Self::preserve_toml_mcp_servers_from_existing_config(
                    &mut effective_settings,
                    existing_value,
                )?;
                Self::preserve_codex_auth_in_backup(
                    &mut effective_settings,
                    existing_value,
                    crate::proxy::providers::is_codex_official_provider(provider),
                )?;
            }

            // 统一会话开关：备份是接管释放时恢复 live 的来源，官方配置的
            // 共享 custom 路由注入必须落在备份里，否则恢复后开关失效。
            crate::codex_config::apply_codex_unified_session_bucket_to_settings(
                provider.category.as_deref(),
                &mut effective_settings,
            )
            .map_err(|e| format!("注入统一会话路由失败: {e}"))?;
        }

        if matches!(app_type_enum, AppType::GrokBuild) {
            let existing_value = self
                .db
                .get_live_backup(app_type)
                .await
                .map_err(|e| format!("读取 {app_type} 现有备份失败: {e}"))?
                .map(|backup| {
                    serde_json::from_str::<Value>(&backup.original_config)
                        .map_err(|e| format!("解析 {app_type} 现有备份失败: {e}"))
                })
                .transpose()?
                .or_else(|| self.read_grok_live().ok());
            if let Some(existing_value) = existing_value.as_ref() {
                Self::preserve_toml_mcp_servers_from_existing_config(
                    &mut effective_settings,
                    existing_value,
                )?;
            }
        }

        let backup_json = match app_type_enum {
            AppType::Claude => serde_json::to_string(&effective_settings)
                .map_err(|e| format!("序列化 Claude 配置失败: {e}"))?,
            AppType::Codex => serde_json::to_string(&effective_settings)
                .map_err(|e| format!("序列化 Codex 配置失败: {e}"))?,
            AppType::GrokBuild => serde_json::to_string(&effective_settings)
                .map_err(|e| format!("序列化 Grok Build 配置失败: {e}"))?,
            AppType::Gemini => {
                // Gemini takeover 仅修改 .env；settings.json（含 mcpServers）保持原样。
                let env_backup = self
                    .gemini_backup_from_provider(&effective_settings)
                    .await?;
                serde_json::to_string(&env_backup)
                    .map_err(|e| format!("序列化 Gemini 配置失败: {e}"))?
            }
            _ => return Err(format!("未知的应用类型: {app_type}")),
        };

        self.db
            .save_live_backup(app_type, &backup_json)
            .await
            .map_err(|e| format!("更新 {app_type} 备份失败: {e}"))?;

        log::info!("已更新 {app_type} Live 备份（热切换）");
        Ok(())
    }

    /// The current Gemini provider's .env variables: its env with the common
    /// config applied, as a switch writes them (none without a current one).
    pub(super) fn current_gemini_provider_env(
        &self,
    ) -> Result<std::collections::HashMap<String, String>, String> {
        let Some(provider) = self.get_current_provider_for_app(&AppType::Gemini)? else {
            return Ok(Default::default());
        };
        let settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::Gemini,
            &provider,
        )
        .map_err(|e| format!("构建 gemini 有效配置失败: {e}"))?;
        crate::gemini_config::json_to_env(&settings)
            .map_err(|e| format!("转换 Gemini 配置失败: {e}"))
    }

    /// The Gemini backup rebuilt for a provider's `effective_settings`
    /// (CCS-222 follow-up). A backup holding the user's .env text (`envRaw`)
    /// keeps that text instead of being rebuilt from the env map: the new
    /// provider's variables are set on their lines, the variables the outgoing
    /// config set and the new one lacks are dropped, and every other line
    /// (comments, blank lines, `export` prefixes, the user's own variables) is
    /// left alone. The outgoing variables are the ones the backup recorded at
    /// the takeover start or its last rebuild, so a caller may rebuild after it
    /// saved the change (a common config edit, an import); a backup without
    /// that record falls back to the current provider's. A backup without
    /// `envRaw`, or an env the text cannot hold, keeps the env map only.
    async fn gemini_backup_from_provider(
        &self,
        effective_settings: &Value,
    ) -> Result<Value, String> {
        use super::live_io::{
            carry_env_text_to_provider, provider_env_keys_json, GEMINI_PROVIDER_ENV_KEYS,
        };

        let env_only = json!({
            "env": effective_settings.get("env").cloned().unwrap_or_else(|| json!({}))
        });
        let previous = self
            .db
            .get_live_backup(AppType::Gemini.as_str())
            .await
            .map_err(|e| format!("读取 gemini 现有备份失败: {e}"))?
            .and_then(|backup| serde_json::from_str::<Value>(&backup.original_config).ok());
        let Some(previous_text) = previous
            .as_ref()
            .and_then(|backup| backup.get("envRaw"))
            .and_then(Value::as_str)
        else {
            return Ok(env_only);
        };

        let previous_keys: std::collections::HashSet<String> = match previous
            .as_ref()
            .and_then(|backup| backup.get(GEMINI_PROVIDER_ENV_KEYS))
            .and_then(Value::as_array)
        {
            Some(keys) => keys
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            None => self.current_gemini_provider_env()?.into_keys().collect(),
        };
        let new_env = crate::gemini_config::json_to_env(effective_settings)
            .map_err(|e| format!("转换 Gemini 配置失败: {e}"))?;
        match carry_env_text_to_provider(previous_text, &previous_keys, &new_env) {
            Ok(text) => {
                let mut backup =
                    crate::gemini_config::env_to_json(&crate::gemini_config::parse_env_file(&text));
                backup["envRaw"] = json!(text);
                backup[GEMINI_PROVIDER_ENV_KEYS] = provider_env_keys_json(&new_env);
                Ok(backup)
            }
            Err(e) => {
                log::warn!("Gemini 备份无法沿用原 .env 文本，改按供应商 env 重建: {e}");
                Ok(env_only)
            }
        }
    }

    /// Switch the proxy target of `app_type` to `provider_id` under the switch
    /// lock. A no-op when the switch to it is already committed, decided under
    /// the lock before any write, so the requests of a burst that failed over to
    /// the same provider rewrite the live config once (CCS-212). Failover paths
    /// use [`Self::hot_switch_provider_if_taken_over`].
    pub async fn hot_switch_provider(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, String> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.hot_switch_provider_locked(app_type, provider_id, true)
            .await
    }

    /// [`Self::hot_switch_provider`] for failover, failback and enabling
    /// failover: `None` (nothing written) when the app's takeover ended before
    /// the switch got the lock. Their callers check the takeover flag before
    /// waiting for the lock, and turning takeover off or stopping with restore
    /// tears it down under the same lock, so the switch must check again or it
    /// moves the current provider away from the restored live config (CCS-217).
    pub async fn hot_switch_provider_if_taken_over(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<Option<HotSwitchOutcome>, String> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        if !self.takeover_still_active(app_type).await? {
            log::info!("{app_type} 已退出代理接管，跳过切换到 {provider_id}");
            return Ok(None);
        }
        self.hot_switch_provider_locked(app_type, provider_id, true)
            .await
            .map(Some)
    }

    /// Under the app's switch lock: the takeover flag is on and the live config
    /// or its backup still carries the takeover. teardown_app restores the live
    /// config and deletes the backup, with or without clearing the flag.
    async fn takeover_still_active(&self, app_type: &str) -> Result<bool, String> {
        let enabled = self
            .db
            .get_proxy_config_for_app(app_type)
            .await
            .map_err(|e| format!("读取 {app_type} 代理配置失败: {e}"))?
            .enabled;
        if !enabled {
            return Ok(false);
        }
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
        let has_backup = self
            .db
            .get_live_backup(app_type_enum.as_str())
            .await
            .map_err(|e| format!("读取 {app_type} 备份失败: {e}"))?
            .is_some();
        Ok(has_backup || self.detect_takeover_in_live_config_for_app(&app_type_enum))
    }

    /// The manual switch (the caller holds the switch lock): re-applies the
    /// provider even when it already is the current one.
    pub(crate) async fn hot_switch_provider_inner(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, String> {
        self.hot_switch_provider_locked(app_type, provider_id, false)
            .await
    }

    async fn hot_switch_provider_locked(
        &self,
        app_type: &str,
        provider_id: &str,
        skip_if_committed: bool,
    ) -> Result<HotSwitchOutcome, String> {
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
        let provider = self
            .db
            .get_provider_by_id(provider_id, app_type)
            .map_err(|e| format!("读取供应商失败: {e}"))?
            .ok_or_else(|| format!("供应商不存在: {provider_id}"))?;

        // Defense-in-depth: only the built-in Codex official provider supports
        // native OpenAI auth passthrough during takeover.
        if provider.category.as_deref() == Some("official")
            && !crate::services::provider::official_provider_supports_proxy_takeover(
                &app_type_enum,
                &provider,
            )
        {
            return Err(
                "代理接管模式下不能切换到官方供应商 (Cannot switch to official provider during proxy takeover)"
                    .to_string(),
            );
        }

        let previous_provider_id =
            crate::settings::get_effective_current_provider(&self.db, &app_type_enum)
                .map_err(|e| format!("读取当前供应商失败: {e}"))?;
        let previous_local_provider_id = crate::settings::get_current_provider(&app_type_enum);
        let logical_target_changed = previous_provider_id.as_deref() != Some(provider_id);

        // A committed switch ends by pointing both the device's current provider
        // and the DB flag at the target; nothing is left to write.
        if skip_if_committed
            && previous_local_provider_id.as_deref() == Some(provider_id)
            && self
                .db
                .get_current_provider(app_type)
                .map_err(|e| format!("读取当前供应商失败: {e}"))?
                .as_deref()
                == Some(provider_id)
        {
            return Ok(HotSwitchOutcome {
                logical_target_changed: false,
            });
        }

        let has_backup = self
            .db
            .get_live_backup(app_type_enum.as_str())
            .await
            .map_err(|e| format!("读取 {app_type} 备份失败: {e}"))?
            .is_some();
        let live_taken_over = self.detect_takeover_in_live_config_for_app(&app_type_enum);
        let should_sync_backup = has_backup || live_taken_over;

        // All fallible backup/live writes must finish before committing the logical
        // current provider. Otherwise a failed hot switch leaves the UI pointing at
        // the new provider while the proxy still serves the old one (and the next
        // query may fall back to the first provider).
        let previous_backup = if should_sync_backup {
            self.db
                .get_live_backup(app_type_enum.as_str())
                .await
                .map_err(|e| format!("读取 {app_type} 原备份失败: {e}"))?
        } else {
            None
        };
        let previous_live_before_direct_write =
            if has_backup && !live_taken_over && matches!(app_type_enum, AppType::Codex) {
                Some(
                    self.read_codex_live()
                        .map_err(|error| format!("读取 Codex 原 Live 配置失败: {error}"))?,
                )
            } else {
                None
            };

        // 先把接管期间 CLI 写入 live 的改动回填给切出的供应商 / 通用配置片段，
        // 否则下面按供应商重建备份与 live 时这些改动会被整体覆盖。
        let backfill = match (
            live_taken_over,
            previous_provider_id.as_deref(),
            previous_backup.as_ref(),
        ) {
            (true, Some(outgoing_id), Some(backup)) => {
                self.capture_live_edits_into_outgoing_provider(&app_type_enum, outgoing_id, backup)
            }
            _ => None,
        };
        let provider = match backfill.as_ref() {
            Some(backfilled) if backfilled.id == provider_id => backfilled.clone(),
            _ => provider,
        };

        let prepare_result: Result<(), String> = async {
            if should_sync_backup {
                self.update_live_backup_from_provider_inner(app_type, &provider)
                    .await?;

                if matches!(app_type_enum, AppType::Claude) {
                    self.sync_claude_live_from_provider_while_proxy_active(&provider)
                        .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::Codex) {
                    self.sync_codex_live_from_provider_while_proxy_active(&provider)
                        .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::GrokBuild) {
                    self.sync_grok_live_from_provider_while_proxy_active(&provider)
                        .await?;
                }
            }

            if has_backup && !live_taken_over && matches!(app_type_enum, AppType::Codex) {
                let effective_settings = build_effective_settings_with_common_config(
                    self.db.as_ref(),
                    &AppType::Codex,
                    &provider,
                )
                .map_err(|e| format!("构建 Codex 有效配置失败: {e}"))?;
                let auth = effective_settings
                    .get("auth")
                    .ok_or_else(|| "Codex 供应商缺少 auth 配置".to_string())?;
                let config_str = effective_settings.get("config").and_then(|v| v.as_str());
                let profile =
                    crate::proxy::providers::resolve_codex_catalog_tool_profile(&provider);

                crate::codex_config::write_codex_provider_live_with_catalog(
                    &effective_settings,
                    provider.category.as_deref(),
                    auth,
                    config_str,
                    profile,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            }

            Ok(())
        }
        .await;

        if let Err(error) = prepare_result {
            self.save_hot_switch_backfill(&app_type_enum, backfill.as_ref());
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_live_before_direct_write.as_ref(),
            )
            .await;
            return Err(error);
        }

        if let Err(error) = crate::settings::set_current_provider(&app_type_enum, Some(provider_id))
        {
            self.save_hot_switch_backfill(&app_type_enum, backfill.as_ref());
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_live_before_direct_write.as_ref(),
            )
            .await;
            return Err(format!("更新本地当前供应商失败: {error}"));
        }
        if let Err(error) = self
            .db
            .set_current_provider(app_type_enum.as_str(), provider_id)
        {
            if let Err(rollback_error) = crate::settings::set_current_provider(
                &app_type_enum,
                previous_local_provider_id.as_deref(),
            ) {
                log::error!("数据库切换失败后恢复本地当前供应商失败: {rollback_error}");
            }
            self.save_hot_switch_backfill(&app_type_enum, backfill.as_ref());
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_live_before_direct_write.as_ref(),
            )
            .await;
            return Err(format!("更新当前供应商失败: {error}"));
        }

        self.save_hot_switch_backfill(&app_type_enum, backfill.as_ref());

        if let Some(server) = self.server.read().await.as_ref() {
            server
                .set_active_target(app_type_enum.as_str(), &provider.id, &provider.name)
                .await;
        }

        Ok(HotSwitchOutcome {
            logical_target_changed,
        })
    }

    #[cfg(test)]
    pub(super) async fn lock_switch_for_test(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    pub(super) fn preserve_toml_mcp_servers_from_existing_config(
        target_settings: &mut Value,
        existing_config: &Value,
    ) -> Result<(), String> {
        let target_obj = target_settings
            .as_object_mut()
            .ok_or_else(|| "TOML 应用备份必须是 JSON 对象".to_string())?;

        let target_config = target_obj
            .get("config")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut target_doc = if target_config.trim().is_empty() {
            toml_edit::DocumentMut::new()
        } else {
            target_config
                .parse::<toml_edit::DocumentMut>()
                .map_err(|e| format!("解析新的 config.toml 失败: {e}"))?
        };

        let existing_config = existing_config
            .get("config")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if existing_config.trim().is_empty() {
            target_obj.insert("config".to_string(), json!(target_doc.to_string()));
            return Ok(());
        }

        let existing_doc = existing_config
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| format!("解析现有 config.toml 备份失败: {e}"))?;

        if let Some(existing_mcp_servers) = existing_doc.get("mcp_servers") {
            match target_doc.get_mut("mcp_servers") {
                Some(target_mcp_servers) => {
                    if let (Some(target_table), Some(existing_table)) = (
                        target_mcp_servers.as_table_like_mut(),
                        existing_mcp_servers.as_table_like(),
                    ) {
                        for (server_id, server_item) in existing_table.iter() {
                            if target_table.get(server_id).is_none() {
                                target_table.insert(server_id, server_item.clone());
                            }
                        }
                    } else {
                        log::warn!(
                            "config.toml contains a non-table mcp_servers section; skipping MCP merge"
                        );
                    }
                }
                None => {
                    target_doc["mcp_servers"] = existing_mcp_servers.clone();
                }
            }
        }

        target_obj.insert("config".to_string(), json!(target_doc.to_string()));
        Ok(())
    }

    pub(super) fn preserve_codex_auth_in_backup(
        target_settings: &mut Value,
        existing_backup: &Value,
        preserve_api_key: bool,
    ) -> Result<(), String> {
        let Some(existing_auth) = existing_backup
            .get("auth")
            .filter(|auth| {
                !Self::codex_auth_has_proxy_placeholder(auth)
                    && (crate::codex_config::codex_auth_has_oauth_login_material(auth)
                        || (preserve_api_key
                            && crate::codex_config::codex_auth_has_login_material(auth)))
            })
            .cloned()
        else {
            return Ok(());
        };

        let Some(target_obj) = target_settings.as_object_mut() else {
            return Ok(());
        };

        let provider_auth = target_obj.get("auth").cloned().unwrap_or_else(|| json!({}));
        if let Some(config_text) = target_obj.get("config").and_then(|value| value.as_str()) {
            let live_config = crate::codex_config::prepare_codex_provider_live_config(
                &provider_auth,
                config_text,
            )
            .map_err(|e| format!("更新 Codex 备份配置失败: {e}"))?;
            target_obj.insert("config".to_string(), json!(live_config));
        }
        target_obj.insert("auth".to_string(), existing_auth);

        Ok(())
    }

    /// 代理模式下切换供应商（热切换，并按需刷新代理安全的 Live 显示字段）。
    /// 接管已结束时不做任何写入并返回错误。
    pub async fn switch_proxy_target(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<(), String> {
        let Some(outcome) = self
            .hot_switch_provider_if_taken_over(app_type, provider_id)
            .await?
        else {
            return Err(format!("{app_type} 未处于代理接管状态，无法切换代理目标"));
        };

        if outcome.logical_target_changed {
            log::info!("代理模式：已切换 {app_type} 的目标供应商为 {provider_id}");
        } else {
            log::debug!("代理模式：{app_type} 已对齐到目标供应商 {provider_id}");
        }
        Ok(())
    }

    // ==================== Live 配置读写辅助方法 ====================
}

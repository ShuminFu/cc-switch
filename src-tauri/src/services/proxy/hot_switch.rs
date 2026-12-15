//! Switching the provider behind a running takeover (backup refresh and hot
//! switch of the proxy target) without touching the live files.

use super::*;

impl ProxyService {
    pub async fn sync_claude_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), TakeoverError> {
        self.sync_claude_live_from_provider_keeping_edits(provider, None)
            .await
    }

    /// Rebuild the taken-over Claude live file for `provider`. With the config
    /// the live file was projected from (`edit_base`: the previous provider's
    /// effective settings or the previous backup), keys the client added
    /// since (enabledPlugins, hooks, permissions, …) are carried over
    /// (CCS-052).
    pub(crate) async fn sync_claude_live_from_provider_keeping_edits(
        &self,
        provider: &Provider,
        edit_base: Option<&Value>,
    ) -> Result<(), TakeoverError> {
        let effective_provider = self.claude_provider_with_effective_settings(provider)?;
        let mut effective_settings = effective_provider.settings_config.clone();
        if let Some(edit_base) = edit_base {
            if let Ok(live) = self.read_claude_live() {
                live_edits::carry_json_additions(
                    &mut effective_settings,
                    &live,
                    edit_base,
                    &live_edits::claude_path_is_owned,
                );
            }
        }
        let (proxy_url, _) = self.build_proxy_urls().await?;

        Self::apply_claude_takeover_fields_for_provider(
            &mut effective_settings,
            &proxy_url,
            &effective_provider,
        );
        self.write_claude_live(&effective_settings)?;
        Ok(())
    }

    pub async fn sync_codex_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), TakeoverError> {
        self.sync_codex_live_from_provider_while_proxy_active_guarded(provider, None, None)
            .await
    }

    pub(crate) async fn sync_codex_live_from_provider_while_proxy_active_guarded(
        &self,
        provider: &Provider,
        outgoing_managed_account_id: Option<&str>,
        expected_outgoing_refresh_token: Option<&str>,
    ) -> Result<(), TakeoverError> {
        let existing_live = self.read_codex_live().ok();
        let mut effective_settings = build_effective_provider_for_live_with_codex_oauth_manager(
            self.db.as_ref(),
            &AppType::Codex,
            provider,
            &self.codex_oauth_manager,
        )
        .map_err(|e| format!("构建 codex 有效配置失败: {e}"))?
        .settings_config;
        if let Some(existing_live) = existing_live.as_ref() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                existing_live,
            )?;
            // CCS-052: trusted projects Codex recorded during takeover.
            if let (Some(target), Some(live)) = (
                effective_settings.get("config").and_then(Value::as_str),
                existing_live.get("config").and_then(Value::as_str),
            ) {
                if let Some(merged) = live_edits::carry_toml_table_entries(
                    target,
                    live,
                    &live_edits::CODEX_CLIENT_TABLES,
                ) {
                    effective_settings["config"] = json!(merged);
                }
            }
        }
        let (_, proxy_codex_base_url) = self.build_proxy_urls().await?;

        Self::apply_codex_takeover_fields_for_provider(
            &mut effective_settings,
            &proxy_codex_base_url,
            provider,
        )?;

        if let (Some(account_id), Some(expected_refresh_token)) =
            (outgoing_managed_account_id, expected_outgoing_refresh_token)
        {
            crate::codex_config::ensure_codex_live_auth_unchanged_for_managed_account(
                account_id,
                expected_refresh_token,
            )
            .map_err(|error| error.to_string())?;
        }

        self.write_codex_takeover_live_for_provider(&effective_settings, Some(provider))?;
        Ok(())
    }

    pub async fn sync_grok_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), TakeoverError> {
        let existing_live = self.read_grok_live().ok();
        let mut effective_settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::GrokBuild,
            provider,
        )
        .map_err(|e| format!("构建 Grok Build 有效配置失败: {e}"))?;
        if let Some(existing_live) = existing_live.as_ref() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                existing_live,
            )?;
        }
        let (proxy_url, _) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
        Self::apply_grok_takeover_fields(&mut effective_settings, &proxy_grok_base_url)?;
        self.write_grok_live(&effective_settings)
    }

    pub(super) fn get_current_provider_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<Option<Provider>, TakeoverError> {
        let Some(current_id) = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| format!("获取 {app_type:?} 当前供应商失败: {e}"))?
        else {
            return Ok(None);
        };

        self.db
            .get_provider_by_id(&current_id, app_type.as_str())
            .map_err(|e| {
                TakeoverError::new(
                    TakeoverErrorKind::Provider,
                    format!("读取 {app_type:?} 当前供应商失败: {e}"),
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

    pub(super) async fn rollback_hot_switch_preparation(
        &self,
        app_type: &AppType,
        previous_backup: Option<&LiveBackup>,
        previous_provider_id: Option<&str>,
        should_sync_backup: bool,
        live_taken_over: bool,
        previous_codex_live_state: Option<&crate::codex_config::CodexLiveStateSnapshot>,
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

        if let Some(previous_live) = previous_codex_live_state {
            if let Err(error) = previous_live.restore_preserving_newer_same_account_auth() {
                log::error!(
                    "{} 热切换失败后恢复 Codex Live 状态失败: {error}",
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
    ) -> Result<Provider, TakeoverError> {
        self.get_current_provider_for_app(app_type)?.ok_or_else(|| {
            TakeoverError::new(
                TakeoverErrorKind::Provider,
                format!("{app_type:?} 当前供应商不存在，无法接管 Live 配置"),
            )
        })
    }

    /// 从供应商配置更新 Live 备份（用于代理模式下的热切换）
    ///
    /// 与 backup_live_config_strict() 不同，此方法从供应商的 settings_config 生成备份，
    /// 而不是从 Live 文件读取（因为 Live 文件已被代理接管）。
    pub async fn update_live_backup_from_provider(
        &self,
        app_type: &str,
        provider: &Provider,
    ) -> Result<(), TakeoverError> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.update_live_backup_from_provider_inner(app_type, provider, None)
            .await
    }

    /// 仅供已持有 per-app 切换锁的调用方使用。
    pub(crate) async fn update_live_backup_from_provider_inner(
        &self,
        app_type: &str,
        provider: &Provider,
        clear_codex_auth_for_account: Option<&str>,
    ) -> Result<(), TakeoverError> {
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("未知的应用类型: {app_type}"))?;
        let mut effective_settings = if matches!(app_type_enum, AppType::Codex) {
            build_effective_provider_for_live_with_codex_oauth_manager(
                self.db.as_ref(),
                &app_type_enum,
                provider,
                &self.codex_oauth_manager,
            )
            .map_err(|e| format!("构建 {app_type} 有效配置失败: {e}"))?
            .settings_config
        } else {
            build_effective_settings_with_common_config(self.db.as_ref(), &app_type_enum, provider)
                .map_err(|e| format!("构建 {app_type} 有效配置失败: {e}"))?
        };

        if matches!(app_type_enum, AppType::Codex) {
            let is_codex_official = crate::proxy::providers::is_codex_official_provider(provider);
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
                if let Some(account_id) = clear_codex_auth_for_account {
                    Self::clear_codex_auth_in_backup(
                        &mut effective_settings,
                        existing_value,
                        account_id,
                    )?;
                } else if provider
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
                    .is_none()
                {
                    Self::preserve_codex_auth_in_backup(
                        &mut effective_settings,
                        existing_value,
                        is_codex_official,
                    )?;
                }
            }

            // 统一会话开关：备份是接管释放时恢复 live 的来源，官方配置的
            // 共享 custom 路由注入必须落在备份里，否则恢复后开关失效。
            crate::codex_config::apply_codex_unified_session_bucket_to_settings(
                if is_codex_official {
                    Some("official")
                } else {
                    provider.category.as_deref()
                },
                &mut effective_settings,
            )
            .map_err(|e| format!("注入统一会话路由失败: {e}"))?;

            if is_codex_official {
                // auth.json keeps rotating independently while takeover is
                // active. Persisting it in the DB backup would later roll a
                // valid R1 generation back to the frozen R0 generation.
                if let Some(root) = effective_settings.as_object_mut() {
                    root.remove("auth");
                }
            }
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
                let env_backup = if let Some(env) = effective_settings.get("env") {
                    json!({ "env": env })
                } else {
                    json!({ "env": {} })
                };
                serde_json::to_string(&env_backup)
                    .map_err(|e| format!("序列化 Gemini 配置失败: {e}"))?
            }
            _ => {
                return Err(TakeoverError::new(
                    TakeoverErrorKind::UnsupportedApp,
                    format!("未知的应用类型: {app_type}"),
                ))
            }
        };

        self.db
            .save_live_backup(app_type, &backup_json)
            .await
            .map_err(|e| format!("更新 {app_type} 备份失败: {e}"))?;

        log::info!("已更新 {app_type} Live 备份（热切换）");
        Ok(())
    }

    pub async fn hot_switch_provider(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, TakeoverError> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.hot_switch_provider_inner(app_type, provider_id).await
    }

    /// Hot switch requested by automatic failover (or circuit recovery).
    /// Unlike a user switch, it is re-validated under the app's switch lock
    /// (CCS-076 / B1-09): it is skipped (`Ok(None)`, nothing written, no
    /// event) when the proxy is no longer running (the app is being torn
    /// down), the app is not taken over, automatic failover was turned off
    /// meanwhile (the tray's explicit pick does that), or the effective
    /// current provider is no longer `expected_current`, the provider the
    /// request started with: a user or another request switched in between,
    /// and that newer choice wins.
    pub async fn failover_switch_provider(
        &self,
        app_type: &str,
        expected_current: Option<&str>,
        provider_id: &str,
    ) -> Result<Option<HotSwitchOutcome>, TakeoverError> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        if !self.is_running().await {
            log::debug!("[Failover] proxy not running, skipping switch of {app_type}");
            return Ok(None);
        }
        let config = self
            .db
            .get_proxy_config_for_app(app_type)
            .await
            .map_err(|e| format!("读取 {app_type} 代理配置失败: {e}"))?;
        if !config.enabled || !config.auto_failover_enabled {
            log::debug!("[Failover] {app_type} takeover or auto failover is off, skipping switch");
            return Ok(None);
        }
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
        let current = crate::settings::get_effective_current_provider(&self.db, &app_type_enum)
            .map_err(|e| format!("读取当前供应商失败: {e}"))?;
        if current.as_deref() != expected_current {
            log::info!(
                "[Failover] {app_type} current provider changed during the request, keeping it"
            );
            return Ok(None);
        }
        self.hot_switch_provider_inner(app_type, provider_id)
            .await
            .map(Some)
    }

    pub(crate) async fn hot_switch_provider_inner(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, TakeoverError> {
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
        let provider = self
            .db
            .get_provider_by_id(provider_id, app_type)
            .map_err(|e| format!("读取供应商失败: {e}"))?
            .ok_or_else(|| format!("供应商不存在: {provider_id}"))?;

        // CCS-047: every hot switch (provider switch, the proxy-target IPC,
        // enabling failover and automatic failover) ends here, so the managed
        // endpoint policy is enforced once for all of them. A broken system
        // policy fails closed too.
        crate::features::policy::enforce_provider_endpoints(&provider)
            .map_err(|e| TakeoverError::new(TakeoverErrorKind::Provider, e.to_string()))?;

        // Defense-in-depth: only Codex official providers support native OpenAI
        // auth passthrough during takeover.
        if provider.category.as_deref() == Some("official")
            && !crate::services::provider::official_provider_supports_proxy_takeover(
                &app_type_enum,
                &provider,
            )
        {
            return Err(
                "代理接管模式下不能切换到官方供应商 (Cannot switch to official provider during proxy takeover)"
                    .into(),
            );
        }

        let previous_provider_id =
            crate::settings::get_effective_current_provider(&self.db, &app_type_enum)
                .map_err(|e| format!("读取当前供应商失败: {e}"))?;
        let previous_provider = previous_provider_id
            .as_deref()
            .map(|id| {
                self.db
                    .get_provider_by_id(id, app_type_enum.as_str())
                    .map_err(|error| format!("读取原供应商失败: {error}"))
            })
            .transpose()?
            .flatten();
        let previous_managed_codex_account_id = previous_provider
            .as_ref()
            .and_then(|provider| provider.meta.as_ref())
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .map(|account_id| account_id.trim().to_string())
            .filter(|account_id| !account_id.is_empty());
        let target_managed_codex_account_id = provider
            .meta
            .as_ref()
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .map(|account_id| account_id.trim().to_string())
            .filter(|account_id| !account_id.is_empty());
        let outgoing_managed_codex_account_id = previous_managed_codex_account_id
            .as_ref()
            .filter(|account_id| target_managed_codex_account_id.as_ref() != Some(*account_id))
            .cloned();
        let previous_local_provider_id = crate::settings::get_current_provider(&app_type_enum);
        let logical_target_changed = previous_provider_id.as_deref() != Some(provider_id);

        let has_backup = self
            .db
            .get_live_backup(app_type_enum.as_str())
            .await
            .map_err(|e| format!("读取 {app_type} 备份失败: {e}"))?
            .is_some();
        let live_taken_over = self.detect_takeover_in_live_config_for_app(&app_type_enum);
        let should_sync_backup = has_backup || live_taken_over;
        let outgoing_live_refresh_token =
            if should_sync_backup && matches!(app_type_enum, AppType::Codex) {
                match outgoing_managed_codex_account_id.as_deref() {
                    Some(account_id) => self
                        .codex_oauth_manager
                        .prepare_live_auth_for_account_switch_away(account_id)
                        .await
                        .map_err(|error| error.to_string())?,
                    None => None,
                }
            } else {
                None
            };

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
        let previous_codex_live_state =
            if should_sync_backup && matches!(app_type_enum, AppType::Codex) {
                Some(
                    crate::codex_config::CodexLiveStateSnapshot::capture()
                        .map_err(|error| format!("捕获 Codex 热切换前状态失败: {error}"))?,
                )
            } else {
                None
            };

        let prepare_result: Result<(), TakeoverError> = async {
            if should_sync_backup {
                self.update_live_backup_from_provider_inner(
                    app_type,
                    &provider,
                    outgoing_managed_codex_account_id.as_deref(),
                )
                .await?;

                if matches!(app_type_enum, AppType::Claude) {
                    // CCS-052: what the live file was projected from. The
                    // previous provider's effective settings tell its own keys
                    // apart from keys the client or user added; without one,
                    // fall back to the previous backup.
                    let edit_base = previous_provider
                        .as_ref()
                        .and_then(|previous| {
                            self.claude_provider_with_effective_settings(previous).ok()
                        })
                        .map(|previous| previous.settings_config)
                        .or_else(|| {
                            previous_backup.as_ref().and_then(|backup| {
                                serde_json::from_str::<Value>(&backup.original_config).ok()
                            })
                        });
                    self.sync_claude_live_from_provider_keeping_edits(
                        &provider,
                        edit_base.as_ref(),
                    )
                    .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::Codex) {
                    self.sync_codex_live_from_provider_while_proxy_active_guarded(
                        &provider,
                        outgoing_managed_codex_account_id.as_deref(),
                        outgoing_live_refresh_token.as_deref(),
                    )
                    .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::GrokBuild) {
                    self.sync_grok_live_from_provider_while_proxy_active(&provider)
                        .await?;
                }
            }

            if has_backup && !live_taken_over && matches!(app_type_enum, AppType::Codex) {
                let effective_provider =
                    build_effective_provider_for_live_with_codex_oauth_manager(
                        self.db.as_ref(),
                        &AppType::Codex,
                        &provider,
                        &self.codex_oauth_manager,
                    )
                    .map_err(|e| format!("构建 Codex 有效配置失败: {e}"))?;
                let effective_settings = &effective_provider.settings_config;
                let auth = effective_settings
                    .get("auth")
                    .ok_or_else(|| "Codex 供应商缺少 auth 配置".to_string())?;
                let config_str = effective_settings.get("config").and_then(|v| v.as_str());
                let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(
                    &effective_provider,
                );

                if let (Some(account_id), Some(expected_refresh_token)) = (
                    outgoing_managed_codex_account_id.as_deref(),
                    outgoing_live_refresh_token.as_deref(),
                ) {
                    crate::codex_config::ensure_codex_live_auth_unchanged_for_managed_account(
                        account_id,
                        expected_refresh_token,
                    )
                    .map_err(|error| error.to_string())?;
                }

                crate::codex_config::write_codex_provider_live_with_catalog(
                    effective_settings,
                    effective_provider.category.as_deref(),
                    auth,
                    config_str,
                    profile,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                if let Some(account_id) = target_managed_codex_account_id.as_deref() {
                    crate::codex_config::record_codex_managed_oauth_live_auth(auth, account_id)
                        .map_err(|error| format!("记录 Codex 托管认证标记失败: {error}"))?;
                }
            }

            if should_sync_backup && matches!(app_type_enum, AppType::Codex) {
                if let Some(account_id) = outgoing_managed_codex_account_id.as_deref() {
                    if let Some(expected_refresh_token) = outgoing_live_refresh_token.as_deref() {
                        crate::codex_config::clear_codex_live_auth_for_managed_account_if_unchanged(
                            account_id,
                            Some(expected_refresh_token),
                        )
                        .map_err(|error| error.to_string())?;
                    } else {
                        crate::codex_config::clear_codex_live_auth_for_managed_account(account_id)
                            .map_err(|error| error.to_string())?;
                    }
                }
            }

            Ok(())
        }
        .await;

        if let Err(error) = prepare_result {
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_codex_live_state.as_ref(),
            )
            .await;
            return Err(error);
        }

        if let Err(error) = crate::settings::set_current_provider(&app_type_enum, Some(provider_id))
        {
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_codex_live_state.as_ref(),
            )
            .await;
            return Err(TakeoverError::new(
                TakeoverErrorKind::Provider,
                format!("更新本地当前供应商失败: {error}"),
            ));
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
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_codex_live_state.as_ref(),
            )
            .await;
            return Err(TakeoverError::new(
                TakeoverErrorKind::Provider,
                format!("更新当前供应商失败: {error}"),
            ));
        }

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
    ) -> Result<(), TakeoverError> {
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

    pub(super) fn clear_codex_auth_in_backup(
        target_settings: &mut Value,
        existing_backup: &Value,
        account_id: &str,
    ) -> Result<(), String> {
        let Some(existing_auth) = existing_backup.get("auth") else {
            return Ok(());
        };
        let Some(target_obj) = target_settings.as_object_mut() else {
            return Err("Codex 备份必须是 JSON 对象".to_string());
        };

        // Access and refresh tokens rotate independently while Codex is running,
        // so backup stripping uses the stable local-account marker plus workspace
        // ID rather than a token fingerprint.
        if crate::codex_config::codex_live_auth_is_managed_chatgpt_login(existing_auth, account_id)
        {
            // Do not copy the outgoing managed bundle over the target. Keep the
            // target provider's own auth material intact (important for a
            // managed -> third-party hot switch); unbound official targets are
            // already empty and official backups are stripped below.
            return Ok(());
        }

        target_obj.insert("auth".to_string(), existing_auth.clone());
        Ok(())
    }

    pub(super) fn preserve_codex_auth_in_backup(
        target_settings: &mut Value,
        existing_backup: &Value,
        preserve_api_key: bool,
    ) -> Result<(), TakeoverError> {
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

    /// 恢复备份到 Codex live 时绝不覆盖官方 ChatGPT 登录。
    ///
    /// 备份是接管开启时的快照，而 live 的 `auth.json` 可能被 Codex
    /// （登录 / token 自刷新）或接管中的托管账号切换更新——所以只要 live
    /// 持有真实登录凭据（非接管占位符），它就比快照新，必须获胜：登录发生在接管期间时备份
    /// 里是第三方 API key（#6277 的循环覆盖链），把它降级进 config 的
    /// `experimental_bearer_token`；备份也是官方形态时它的 tokens 只是旧
    /// 副本，同样不写回。摘掉备份 auth 槽后 `write_codex_live_verbatim`
    /// 只写 config.toml，live 登录零接触。判定用
    /// `codex_auth_has_credential_login_material`——`last_refresh` /
    /// `tokens.account_id` 等元数据残留不算登录，既不让 sk-+元数据形态的
    /// 备份逃过降级，也不把元数据残留的 live 误当官方登录。与
    /// `auth.json` 独立读取，避免损坏的 config.toml 掩盖有效登录。官方
    /// provider 缺失 auth 文件时也必须保留，因为它表示接管期间主动登出；
    /// 当前 provider 无法归类时沿用备份侧的保守策略，不回放未知来源的旧凭据。
    /// 与 `preserve_codex_auth_in_backup` 语义对称（那边保护备份方向），同样
    /// 不受"非接管切换保留官方登录"设置门控（接管子系统的既有不变量是
    /// 无条件不清官方登录）。
    pub(super) fn preserve_codex_oauth_login_on_restore(
        &self,
        target: &mut Value,
    ) -> Result<CodexAuthFileSnapshot, String> {
        let auth_snapshot = CodexAuthFileSnapshot::capture()?;
        let live_auth = auth_snapshot.value()?;
        let live_has_login = live_auth.as_ref().is_some_and(|auth| {
            !Self::codex_auth_has_proxy_placeholder(auth)
                && crate::codex_config::codex_auth_has_credential_login_material(auth)
        });
        let Some(target_obj) = target.as_object_mut() else {
            return Ok(auth_snapshot);
        };

        if live_has_login {
            if let Some(config_text) = target_obj
                .get("config")
                .and_then(|value| value.as_str())
                .map(str::to_string)
            {
                let provider_auth = target_obj.get("auth").cloned().unwrap_or_else(|| json!({}));
                match crate::codex_config::prepare_codex_provider_live_config(
                    &provider_auth,
                    &config_text,
                ) {
                    Ok(live_config) => {
                        target_obj.insert("config".to_string(), json!(live_config));
                    }
                    Err(e) => {
                        // 降级失败时仍优先保住登录：API key 可从 DB 供应商配置随时
                        // 重新落盘，OAuth 登录被覆盖则只能重新登录。
                        log::warn!(
                            "Codex 恢复：备份 API key 降级进 config 失败，仅跳过 auth 覆盖: {e}"
                        );
                    }
                }
            }
            target_obj.remove("auth");
            log::info!(
                "Codex 恢复：live 持有官方 ChatGPT 登录凭据（恒比备份快照新），保留登录，仅恢复 config"
            );
            return Ok(auth_snapshot);
        }

        let missing_preservable_auth =
            live_auth.is_none() && self.should_preserve_current_codex_auth()?;
        if missing_preservable_auth {
            target_obj.remove("auth");
            log::info!("Codex 恢复：保留当前缺失的 auth 状态，仅恢复 config");
        }
        Ok(auth_snapshot)
    }

    /// 代理模式下切换供应商（热切换，并按需刷新代理安全的 Live 显示字段）
    pub async fn switch_proxy_target(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<(), TakeoverError> {
        let app = AppType::from_str(app_type).map_err(TakeoverError::with(
            TakeoverErrorKind::UnsupportedApp,
            "无效的应用类型",
        ))?;
        if !app.supports_local_proxy() {
            return Err(TakeoverError::new(
                TakeoverErrorKind::UnsupportedApp,
                format!("{} 不支持本地路由", app.as_str()),
            ));
        }
        let outcome = self.hot_switch_provider(app_type, provider_id).await?;

        if outcome.logical_target_changed {
            log::info!("代理模式：已切换 {app_type} 的目标供应商为 {provider_id}");
        } else {
            log::debug!("代理模式：{app_type} 已对齐到目标供应商 {provider_id}");
        }
        Ok(())
    }

    /// 接管 Codex 时，本地客户端必须继续以 Responses wire API 访问代理。
    /// 真实上游是否走 Chat Completions 由 provider 配置决定，并在代理内部转换。
    pub(super) fn apply_codex_proxy_toml_config_for_provider(
        toml_str: &str,
        proxy_url: &str,
        provider: Option<&Provider>,
    ) -> Result<String, TakeoverError> {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return crate::codex_config::apply_codex_official_proxy_route(toml_str, proxy_url)
                .map_err(TakeoverError::with(
                    TakeoverErrorKind::LiveWrite,
                    "生成 Codex 官方接管配置失败",
                ));
        }

        let updated = crate::codex_config::update_codex_toml_field(toml_str, "base_url", proxy_url)
            .map_err(|e| format!("更新 Codex 代理地址失败: {e}"))?;
        let mut updated =
            crate::codex_config::update_codex_toml_field(&updated, "wire_api", "responses")
                .map_err(|e| format!("更新 Codex wire_api 失败: {e}"))?;

        if let Some(upstream_model) =
            provider.and_then(crate::proxy::providers::codex_provider_upstream_model)
        {
            updated =
                crate::codex_config::update_codex_toml_field(&updated, "model", &upstream_model)
                    .map_err(|e| format!("更新 Codex 上游模型失败: {e}"))?;
        }

        Ok(updated)
    }

    pub(super) fn apply_codex_takeover_auth_placeholder(
        settings: &mut Value,
        provider: Option<&Provider>,
    ) {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return;
        }

        if let Some(auth) = settings.get_mut("auth").and_then(|v| v.as_object_mut()) {
            auth.insert("OPENAI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
        } else if let Some(root) = settings.as_object_mut() {
            root.insert(
                "auth".to_string(),
                json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
            );
        }
    }

    pub(super) fn apply_codex_takeover_fields_for_provider(
        settings: &mut Value,
        proxy_base_url: &str,
        provider: &Provider,
    ) -> Result<(), TakeoverError> {
        Self::apply_codex_takeover_auth_placeholder(settings, Some(provider));
        let config_text = settings
            .get("config")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let projected = Self::apply_codex_proxy_toml_config_for_provider(
            &config_text,
            proxy_base_url,
            Some(provider),
        )?;
        settings["config"] = json!(projected);
        Self::attach_codex_model_catalog_from_provider(settings, Some(provider));
        Ok(())
    }

    pub(super) fn attach_codex_model_catalog_from_provider(
        live_config: &mut Value,
        provider: Option<&Provider>,
    ) {
        let Some(provider) = provider else {
            return;
        };

        let model_catalog = provider
            .settings_config
            .get("modelCatalog")
            .cloned()
            .unwrap_or_else(|| json!({ "models": [] }));

        if let Some(root) = live_config.as_object_mut() {
            root.insert("modelCatalog".to_string(), model_catalog);
        }
    }
}

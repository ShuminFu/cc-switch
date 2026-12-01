//! Hot-switching the proxy target and keeping the live backup in sync.
//!
//! Split out of `services/proxy.rs` (REF-02).

use super::*;
use crate::services::proxy::error::{proxy_err, ProxyServiceError};

impl ProxyService {
    /// 从供应商配置更新 Live 备份（用于代理模式下的热切换）
    ///
    /// 与 backup_live_configs() 不同，此方法从供应商的 settings_config 生成备份，
    /// 而不是从 Live 文件读取（因为 Live 文件已被代理接管）。
    pub async fn update_live_backup_from_provider(
        &self,
        app_type: &str,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.update_live_backup_from_provider_inner(app_type, provider)
            .await
    }

    /// 仅供已持有 per-app 切换锁的调用方使用。
    pub(super) async fn update_live_backup_from_provider_inner(
        &self,
        app_type: &str,
        provider: &Provider,
    ) -> Result<(), ProxyServiceError> {
        let app_type_enum = AppType::from_str(app_type)
            .map_err(|_| proxy_err!("common.unknownAppType", app_type))?;
        let mut effective_settings =
            build_effective_settings_with_common_config(self.db.as_ref(), &app_type_enum, provider)
                .map_err(|e| proxy_err!("takeover.buildConfigFailed", app_type, e))?;

        let live = crate::services::app_registry::get(&app_type_enum)
            .takeover()
            .ok_or_else(|| proxy_err!("common.unknownAppType", app_type))?;
        if live.backup_merges_existing() {
            let existing_backup_value =
                crate::commands::run_blocking(|| self.db.get_live_backup_sync(app_type))
                    .map_err(|e| proxy_err!("takeover.readExistingBackupFailed", app_type, e))?
                    .map(|backup| {
                        serde_json::from_str::<Value>(&backup.original_config).map_err(|e| {
                            proxy_err!("takeover.parseExistingBackupFailed", app_type, e)
                        })
                    })
                    .transpose()?;
            // A stale takeover marker can survive without its DB backup (for
            // example after a partial cleanup). In that abnormal state the live
            // file is still the only copy of the user's settings, so use it as
            // the preservation source instead.
            let existing_backup_value = existing_backup_value.or_else(|| live.read(self).ok());
            live.merge_existing_into_backup(
                &mut effective_settings,
                existing_backup_value.as_ref(),
                provider,
            )?;
        }

        let backup_json = serde_json::to_string(&live.backup_payload(&effective_settings))
            .map_err(|e| proxy_err!("takeover.serializeConfigFailed", app = live.label(), e))?;

        crate::commands::run_blocking(|| self.db.save_live_backup(app_type, &backup_json))
            .map_err(|e| proxy_err!("takeover.updateBackupFailed", app_type, e))?;

        log::info!("已更新 {app_type} Live 备份（热切换）");
        Ok(())
    }

    pub async fn hot_switch_provider(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, ProxyServiceError> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.hot_switch_provider_inner(app_type, provider_id).await
    }

    pub(crate) async fn hot_switch_provider_inner(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, ProxyServiceError> {
        let app_type_enum = AppType::from_str(app_type)
            .map_err(|_| proxy_err!("common.invalidAppTypeNamed", app_type))?;
        let provider = self
            .db
            .get_provider_by_id(provider_id, app_type)
            .map_err(|e| proxy_err!("provider.readFailed", e))?
            .ok_or_else(|| proxy_err!("provider.notFoundColon", provider_id))?;

        // Defense-in-depth: only the built-in Codex official provider supports
        // native OpenAI auth passthrough during takeover.
        if provider.category.as_deref() == Some("official")
            && !crate::services::provider::official_provider_supports_proxy_takeover(
                &app_type_enum,
                &provider,
            )
        {
            return Err(proxy_err!("proxy.cannotSwitchToOfficial"));
        }

        let previous_provider_id =
            crate::settings::get_effective_current_provider(&self.db, &app_type_enum)
                .map_err(|e| proxy_err!("provider.readCurrentFailed", e))?;
        let previous_local_provider_id = crate::settings::get_current_provider(&app_type_enum);
        let logical_target_changed = previous_provider_id.as_deref() != Some(provider_id);

        let has_backup =
            crate::commands::run_blocking(|| self.db.get_live_backup_sync(app_type_enum.as_str()))
                .map_err(|e| proxy_err!("takeover.readBackupFailed", app_type, e))?
                .is_some();
        let live_taken_over = self.detect_takeover_in_live_config_for_app(&app_type_enum);
        let should_sync_backup = has_backup || live_taken_over;

        // All fallible backup/live writes must finish before committing the logical
        // current provider. Otherwise a failed hot switch leaves the UI pointing at
        // the new provider while the proxy still serves the old one (and the next
        // query may fall back to the first provider).
        let previous_backup = if should_sync_backup {
            crate::commands::run_blocking(|| self.db.get_live_backup_sync(app_type_enum.as_str()))
                .map_err(|e| proxy_err!("takeover.readOriginalBackupFailed", app_type, e))?
        } else {
            None
        };
        // Apps that write the provider straight into a live config the proxy
        // backed up but does not currently own (Codex) snapshot it first so a
        // failed switch can be rolled back.
        let direct_write = crate::services::app_registry::get(&app_type_enum)
            .takeover()
            .filter(|_| has_backup && !live_taken_over);
        let previous_live_before_direct_write =
            match direct_write.and_then(|takeover| takeover.read_live_before_direct_write(self)) {
                Some(read) => Some(read?),
                None => None,
            };
        let direct_write = direct_write.filter(|_| previous_live_before_direct_write.is_some());

        let prepare_result: Result<(), ProxyServiceError> = async {
            if should_sync_backup {
                self.update_live_backup_from_provider_inner(app_type, &provider)
                    .await?;

                self.resync_live_from_provider_on_hot_switch(
                    &app_type_enum,
                    &provider,
                    live_taken_over,
                )
                .await?;
            }

            if let Some(takeover) = direct_write {
                takeover.write_live_directly(self, &provider)?;
                // FIX-19: CC Switch wrote this, not the user.
                self.record_takeover_snapshot(&app_type_enum, false);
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
                previous_live_before_direct_write.as_ref(),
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
                previous_live_before_direct_write.as_ref(),
            )
            .await;
            return Err(proxy_err!("provider.updateLocalCurrentFailed", error));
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
                previous_live_before_direct_write.as_ref(),
            )
            .await;
            return Err(proxy_err!("provider.updateCurrentFailed", error));
        }

        // The proxy does not own this app's live file yet (no backup, not taken
        // over): the switch must still land in the live config, exactly like a
        // switch without the proxy. Otherwise enabling takeover right after
        // would back up the previous provider's live file and releasing
        // takeover would restore it while this provider is current.
        if !should_sync_backup && logical_target_changed {
            self.write_untaken_live_from_provider(&app_type_enum, &provider);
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

    /// Write `provider` into a live config the proxy has not taken over.
    /// Best effort: the current provider is already committed; on failure the
    /// live file keeps the previous provider (the pre-fix behaviour).
    fn write_untaken_live_from_provider(&self, app_type: &AppType, provider: &Provider) {
        let app = crate::services::app_registry::get(app_type);
        let Some(live) = app.takeover() else {
            return;
        };
        if live.read(self).is_err() {
            // No live config to keep in sync.
            return;
        }
        if let Err(error) = app.write_live(provider) {
            log::warn!(
                "{} 代理模式切换后同步 Live 配置失败（Live 仍为原供应商）: {error}",
                app_type.as_str()
            );
        }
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
    ) -> Result<(), ProxyServiceError> {
        let target_obj = target_settings
            .as_object_mut()
            .ok_or_else(|| proxy_err!("takeover.tomlBackupNotObject"))?;

        let target_config = target_obj
            .get("config")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut target_doc = if target_config.trim().is_empty() {
            toml_edit::DocumentMut::new()
        } else {
            target_config
                .parse::<toml_edit::DocumentMut>()
                .map_err(|e| proxy_err!("takeover.parseNewConfigTomlFailed", e))?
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
            .map_err(|e| proxy_err!("takeover.parseConfigTomlBackupFailed", e))?;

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
    ) -> Result<(), ProxyServiceError> {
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
            .map_err(|e| proxy_err!("takeover.codexUpdateBackupFailed", e))?;
            target_obj.insert("config".to_string(), json!(live_config));
        }
        target_obj.insert("auth".to_string(), existing_auth);

        Ok(())
    }

    /// 代理模式下切换供应商（热切换，并按需刷新代理安全的 Live 显示字段）
    pub async fn switch_proxy_target(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<(), ProxyServiceError> {
        let outcome = self.hot_switch_provider(app_type, provider_id).await?;

        if outcome.logical_target_changed {
            log::info!("代理模式：已切换 {app_type} 的目标供应商为 {provider_id}");
        } else {
            log::debug!("代理模式：{app_type} 已对齐到目标供应商 {provider_id}");
        }
        Ok(())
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
            Some(backup) => crate::commands::run_blocking(|| {
                self.db
                    .save_live_backup(app_type.as_str(), &backup.original_config)
            }),
            None => crate::commands::run_blocking(|| self.db.delete_live_backup(app_type.as_str())),
        };
        if let Err(error) = rollback_result {
            log::error!("{} 热切换失败后恢复原备份失败: {error}", app_type.as_str());
        }

        if let Some(previous_live) = previous_live_before_direct_write {
            let restored = match crate::services::app_registry::get(app_type).takeover() {
                Some(takeover) => takeover.restore_live_verbatim(self, previous_live),
                None => Ok(()),
            };
            if let Err(error) = restored {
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

        let live_result = self
            .resync_live_from_provider_on_hot_switch(app_type, &previous_provider, live_taken_over)
            .await;
        if let Err(error) = live_result {
            log::error!(
                "{} 热切换失败后恢复原 Live 配置失败: {error}",
                app_type.as_str()
            );
        }
    }

    /// Rebuild the live config from `provider` during a hot switch (or its
    /// rollback) for the apps whose takeover implementation asks for it.
    async fn resync_live_from_provider_on_hot_switch(
        &self,
        app_type: &AppType,
        provider: &Provider,
        live_taken_over: bool,
    ) -> Result<(), ProxyServiceError> {
        let Some(live) = crate::services::app_registry::get(app_type).takeover() else {
            return Ok(());
        };
        if !live.resyncs_live_on_hot_switch(live_taken_over) {
            return Ok(());
        }
        let urls = self.takeover_urls().await?;
        live.sync_live_from_provider(self, &urls, provider)?;
        // FIX-19: CC Switch rewrote the live config; record it as takeover's.
        self.record_takeover_snapshot(app_type, false);
        Ok(())
    }
}

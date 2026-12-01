//! Restoring live configs, cleaning takeover placeholders and crash recovery.
//!
//! Split out of `services/proxy.rs` (REF-02).

use super::*;
use crate::services::proxy::error::{proxy_err, ProxyServiceError};

impl ProxyService {
    /// FIX-19: one restore path. Kept as a name for the takeover call sites; it is
    /// the backup → SSOT → placeholder-cleanup restore with the release merge.
    pub(super) async fn restore_live_config_for_app_inner(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        // Non-takeover apps have no live backup to restore.
        if crate::services::app_registry::get(app_type)
            .takeover()
            .is_none()
        {
            return Ok(());
        }
        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await
    }

    /// FIX-19: the config to write back on release: the backup merged with the
    /// edits made to the live config while takeover owned it. Without a
    /// snapshot of what takeover wrote (older takeover, unreadable live) this
    /// is the backup itself.
    fn release_config(&self, app_type: &AppType, backup: &Value) -> Value {
        let Some(taken) = super::release_merge::load_snapshot(app_type) else {
            return backup.clone();
        };
        let Some(live) = crate::services::app_registry::get(app_type).takeover() else {
            return backup.clone();
        };
        match live.read(self) {
            Ok(current) => super::release_merge::merge_release(backup, &taken, &current),
            Err(e) => {
                log::warn!(
                    "{}: live config unreadable on release ({e}); restoring the backup",
                    app_type.as_str()
                );
                backup.clone()
            }
        }
    }

    /// 恢复原始 Live 配置
    pub(super) async fn restore_live_configs(&self) -> Result<(), ProxyServiceError> {
        let mut errors = Vec::new();

        for app_type in app_live::takeover_apps().map(|live| live.app()) {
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
            Err(ProxyServiceError::other(
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("；"),
            ))
        }
    }

    pub(super) async fn restore_live_config_for_app_with_fallback(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let _guard = self.switch_locks.lock_for_app(app_type.as_str()).await;
        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await
    }

    pub(crate) async fn restore_live_config_for_app_with_fallback_inner(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let app_type_str = app_type.as_str();

        // 1) 优先从 Live 备份恢复（这是"原始 Live"的唯一可靠来源）
        let backup = crate::commands::run_blocking(|| self.db.get_live_backup_sync(app_type_str))
            .map_err(|e| proxy_err!("takeover.getLiveBackupFailed", app_type_str, e))?;
        if let Some(backup) = backup {
            let config: Value = serde_json::from_str(&backup.original_config)
                .map_err(|e| proxy_err!("takeover.parseAppBackupFailed", app_type_str, e))?;

            // 备份若是代理占位符（异常历史：上次 stop 失败导致 Live 留在了代理状态，
            // 下次接管时又被错误地备份成"原始 Live"），不能直接用 — 否则 stop 后
            // Live 永远卡在 127.0.0.1:15721。落到下面的 SSOT 兜底重建。
            if Self::live_has_proxy_placeholder_for_app(app_type, &config) {
                log::warn!(
                    "{app_type_str} 备份本身已是代理占位符（异常历史状态），跳过备份，改走 SSOT 重建 Live"
                );
            } else {
                let merged = self.release_config(app_type, &config);
                self.write_live_config_for_app(app_type, &merged)?;
                super::release_merge::clear_snapshot(app_type);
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
    ) -> Result<(), ProxyServiceError> {
        match crate::services::app_registry::get(app_type).takeover() {
            Some(live) => live.write(self, config),
            None => Err(super::app_live::unsupported()),
        }
    }

    pub fn detect_takeover_in_live_config_for_app(&self, app_type: &AppType) -> bool {
        crate::services::app_registry::get(app_type).is_taken_over(self)
    }

    /// 当 Live 备份缺失时，尝试用 SSOT（当前供应商）写回 Live，以解除占位符接管。
    ///
    /// 返回值：
    /// - Ok(true)：已成功写回
    /// - Ok(false)：缺少当前供应商/供应商不存在/供应商本身含占位符，无法写回
    pub(super) fn restore_live_from_ssot_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<bool, ProxyServiceError> {
        let current_id = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| {
                proxy_err!(
                    "takeover.getCurrentProviderFailed",
                    app_type = format!("{:?}", app_type),
                    e
                )
            })?;

        let Some(current_id) = current_id else {
            return Ok(false);
        };

        let providers = self.db.get_all_providers(app_type.as_str()).map_err(|e| {
            proxy_err!(
                "takeover.readProvidersFailed",
                app_type = format!("{:?}", app_type),
                e
            )
        })?;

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

        write_live_with_common_config(self.db.as_ref(), app_type, provider).map_err(|e| {
            proxy_err!(
                "takeover.writeLiveFailed",
                app_type = format!("{:?}", app_type),
                e
            )
        })?;

        Ok(true)
    }

    pub(super) fn cleanup_takeover_placeholders_in_live_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        crate::services::app_registry::get(app_type).strip_placeholders(self)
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

    pub(super) async fn live_takeover_matches_current_proxy(
        &self,
        app_type: &AppType,
    ) -> Result<bool, ProxyServiceError> {
        let urls = self.takeover_urls().await?;
        match crate::services::app_registry::get(app_type).takeover() {
            Some(live) => live.live_matches_proxy(self, &urls),
            None => Ok(false),
        }
    }

    /// 检查是否处于 Live 接管模式
    pub async fn is_takeover_active(&self) -> Result<bool, ProxyServiceError> {
        let status = self.get_takeover_status().await?;
        Ok(status.claude || status.codex || status.gemini || status.grokbuild)
    }

    /// 从异常退出中恢复（启动时调用）
    ///
    /// 检测到 Live 备份残留时调用此方法。
    /// 会恢复 Live 配置、清除接管标志、删除备份。
    pub async fn recover_from_crash(&self) -> Result<(), ProxyServiceError> {
        // 1. 恢复 Live 配置
        self.restore_live_configs().await?;

        // 2. 清除接管标志
        crate::commands::run_blocking(|| self.db.set_live_takeover_active_sync(false))
            .map_err(|e| proxy_err!("proxy.clearTakeoverStateFailed", e))?;

        // 3. 删除备份
        crate::commands::run_blocking(|| self.db.delete_all_live_backups_sync())
            .map_err(|e| proxy_err!("proxy.deleteBackupFailed", e))?;

        log::info!("已从异常退出中恢复 Live 配置");
        Ok(())
    }

    /// 检测 Live 配置是否处于"被接管"的残留状态
    ///
    /// 用于兜底处理：当数据库备份缺失但 Live 文件已经写成代理占位符时，
    /// 启动流程可以据此触发恢复逻辑。
    pub fn detect_takeover_in_live_configs(&self) -> bool {
        crate::services::app_registry::all().any(|app| app.is_taken_over(self))
    }

    /// 判断给定的 Live/备份配置是否已被代理接管（包含占位符）
    ///
    /// 用途：检测"备份里存的其实是代理配置"这种异常历史状态。
    /// 如果发现，备份不可信，备份路径不能写入（否则会把代理配置固化进备份槽），
    /// 恢复路径不能读取（否则会把代理占位符原样写回 Live，永久卡在代理地址）。
    /// 两种情况下都应该走 SSOT 兜底重建 Live。
    pub(super) fn live_has_proxy_placeholder_for_app(app_type: &AppType, config: &Value) -> bool {
        crate::services::app_registry::get(app_type)
            .takeover()
            .map(|live| live.has_proxy_placeholder(config))
            .unwrap_or(false)
    }
}

//! Live-config backups taken before takeover rewrites an app.
//!
//! Both entry points walk the app registry: adding a takeover-capable app
//! needs no change here.

use super::app_live::TakeoverLive;
use super::*;
use crate::services::proxy::error::{proxy_err, ProxyServiceError};

impl ProxyService {
    /// 备份各应用的 Live 配置（尽力而为：Live 配置不存在/读取失败的应用跳过）
    pub(super) async fn backup_live_configs(&self) -> Result<(), ProxyServiceError> {
        for live in crate::services::app_registry::all().filter_map(|a| a.takeover()) {
            if let Ok(config) = live.read(self) {
                self.save_live_backup_unless_taken_over(live, &config, live.label())
                    .await?;
            }
        }

        log::info!("已备份所有应用的 Live 配置");
        Ok(())
    }

    /// 备份指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    pub(super) async fn backup_live_config_strict(
        &self,
        app_type: &AppType,
    ) -> Result<(), ProxyServiceError> {
        let live = crate::services::app_registry::get(app_type)
            .takeover()
            .ok_or_else(app_live::unsupported)?;
        let config = live.read(self)?;
        self.save_live_backup_unless_taken_over(live, &config, app_type.as_str())
            .await
    }

    /// Store `config` as the app's takeover backup. `name` is used in error
    /// messages.
    async fn save_live_backup_unless_taken_over(
        &self,
        live: &dyn TakeoverLive,
        config: &Value,
        name: &str,
    ) -> Result<(), ProxyServiceError> {
        let app = live.app();
        let app_type_str = app.as_str();

        // 跳过已被代理接管的 Live：避免把代理占位符当作"原始 Live"存进备份槽。
        // 否则下次 start_with_takeover 在异常历史状态下（Live 已是占位符）再次
        // 备份，会用代理配置覆盖一个原本正常的备份；之后 stop 恢复时即便走到
        // 备份路径也会把代理占位符再写回 Live，永久卡在 127.0.0.1:15721。
        if live.has_proxy_placeholder(config) {
            log::warn!(
                "{app_type_str} Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live"
            );
            return Ok(());
        }

        let json_str = serde_json::to_string(config)
            .map_err(|e| proxy_err!("takeover.serializeNamedConfigFailed", name, e))?;
        // FIX-19: a new backup starts a new takeover; a snapshot from an
        // earlier one must not be merged against it.
        super::release_merge::clear_snapshot(&app);
        crate::commands::run_blocking(|| self.db.save_live_backup(app_type_str, &json_str))
            .map_err(|e| proxy_err!("takeover.backupNamedConfigFailed", name, e))
    }

    /// FIX-19: remember what takeover just wrote to `app`'s live config, so the
    /// release can tell takeover's values from edits made while it was active.
    /// With `only_if_taken_over`, a live config that does not point at the proxy
    /// (takeover skipped it) is not recorded.
    pub(super) fn record_takeover_snapshot(&self, app: &AppType, only_if_taken_over: bool) {
        let Some(live) = crate::services::app_registry::get(app).takeover() else {
            return;
        };
        let Ok(config) = live.read(self) else {
            return;
        };
        if only_if_taken_over && !live.has_proxy_placeholder(&config) {
            return;
        }
        if let Err(e) = super::release_merge::save_snapshot(app, &config) {
            log::warn!(
                "{}: could not record the takeover snapshot: {e}",
                app.as_str()
            );
        }
    }
}

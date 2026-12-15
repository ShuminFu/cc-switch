//! The session's app config dir: resolved once, frozen, and reported.

use std::path::PathBuf;

use crate::app_store::{self, ConfiguredOverride};

/// The configured override (if any) and the directory this session uses.
pub(crate) struct AppConfigDirs {
    configured: ConfiguredOverride,
    effective: PathBuf,
}

/// 启动时解析一次 Store 覆盖配置并冻结本次会话的配置目录（日志/数据库/备份/Skills 共用）。
/// 解析结果在日志系统就绪后再由 [`log_resolution`] 记录。
pub(crate) fn freeze(app: &tauri::AppHandle) -> AppConfigDirs {
    let configured = app_store::init_app_config_dir_override(app);
    let effective = crate::config::freeze_app_config_dir();
    crate::panic_hook::init_app_config_dir(effective.clone());
    AppConfigDirs {
        configured,
        effective,
    }
}

/// 记录本次会话使用的数据目录；配置的目录缺失时通知前端已回退到默认目录。
pub(crate) fn log_resolution(dirs: &AppConfigDirs) {
    let effective = &dirs.effective;
    match &dirs.configured {
        ConfiguredOverride::Missing(configured) => {
            log::warn!(
                "配置的数据目录不存在（可能尚未挂载）: {}，本次会话改用默认目录: {}",
                configured.display(),
                effective.display()
            );
            crate::init_status::set_app_config_dir_fallback(
                crate::init_status::AppConfigDirFallbackPayload {
                    configured: configured.display().to_string(),
                    effective: effective.display().to_string(),
                },
            );
        }
        ConfiguredOverride::Present(_) => {
            log::info!("使用配置的数据目录: {}", effective.display());
        }
        ConfiguredOverride::Unreadable(reason) => {
            log::warn!(
                "无法读取配置的数据目录（{reason}），本次会话使用默认目录: {}",
                effective.display()
            );
        }
        ConfiguredOverride::None => {
            log::info!("使用默认数据目录: {}", effective.display());
        }
    }
}

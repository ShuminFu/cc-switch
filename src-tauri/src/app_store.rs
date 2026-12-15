use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri_plugin_store::StoreExt;

use crate::error::AppError;

/// Store 中的键名
const STORE_KEY_APP_CONFIG_DIR: &str = "app_config_dir_override";

/// 启动时解析一次的 app_config_dir 覆盖路径。
///
/// 只在 bootstrap 阶段写入一次（[`init_app_config_dir_override`]），之后整个会话保持不变：
/// 数据库、备份、Skills 等目录因此始终位于同一个根目录下。修改覆盖配置只写入 Store，
/// 需重启后生效。
static APP_CONFIG_DIR_OVERRIDE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// 获取本次会话生效的 app_config_dir 覆盖路径（bootstrap 之前为 None）
pub fn get_app_config_dir_override() -> Option<PathBuf> {
    APP_CONFIG_DIR_OVERRIDE.get().cloned().flatten()
}

/// Store 中配置的覆盖目录
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfiguredOverride {
    /// 未配置
    None,
    /// 已配置，且目录存在
    Present(PathBuf),
    /// 已配置，但目录当前不存在（未挂载的外部/网络盘等）
    Missing(PathBuf),
    /// Store 无法读取或其中的值无效（附原因），本次会话使用默认目录
    Unreadable(String),
}

impl ConfiguredOverride {
    /// 配置的路径（无论是否存在）
    pub fn configured_path(&self) -> Option<&PathBuf> {
        match self {
            Self::None | Self::Unreadable(_) => None,
            Self::Present(path) | Self::Missing(path) => Some(path),
        }
    }

    /// 启动时据此生效的覆盖目录：仅当目录存在时生效
    pub(crate) fn effective(&self) -> Option<PathBuf> {
        match self {
            Self::Present(path) => Some(path.clone()),
            Self::None | Self::Missing(_) | Self::Unreadable(_) => None,
        }
    }
}

/// 解析 Store 中的原始值（不触碰任何缓存，不写日志）
fn parse_configured_override(value: Option<Value>) -> ConfiguredOverride {
    match value {
        Some(Value::String(path_str)) => {
            let path_str = path_str.trim();
            if path_str.is_empty() {
                return ConfiguredOverride::None;
            }
            let path = resolve_path(path_str);
            if path.exists() {
                ConfiguredOverride::Present(path)
            } else {
                ConfiguredOverride::Missing(path)
            }
        }
        Some(_) => ConfiguredOverride::Unreadable(format!(
            "Store 中的 {STORE_KEY_APP_CONFIG_DIR} 类型不正确，应为字符串"
        )),
        None => ConfiguredOverride::None,
    }
}

/// 从 Store 读取配置的覆盖目录。只读：不改变本次会话生效的目录。
pub fn read_configured_override(app: &tauri::AppHandle) -> ConfiguredOverride {
    let configured = resolve_configured_override(app);
    if let ConfiguredOverride::Unreadable(reason) = &configured {
        log::warn!("{reason}");
    }
    configured
}

/// 同 [`read_configured_override`]，但不写日志：bootstrap 解析时日志系统尚未就绪，
/// 问题随结果返回，由调用方在日志就绪后记录。
fn resolve_configured_override(app: &tauri::AppHandle) -> ConfiguredOverride {
    match app.store_builder("app_paths.json").build() {
        Ok(store) => parse_configured_override(store.get(STORE_KEY_APP_CONFIG_DIR)),
        Err(e) => ConfiguredOverride::Unreadable(format!("无法创建 Store: {e}")),
    }
}

/// bootstrap 专用：从 Store 解析覆盖目录并冻结为本次会话的生效值。
///
/// 返回解析结果，供调用方在日志系统就绪后记录，并在目录缺失时通过 init status 告知前端。
/// 重复调用不会改变已冻结的值。
pub(crate) fn init_app_config_dir_override(app: &tauri::AppHandle) -> ConfiguredOverride {
    let configured = resolve_configured_override(app);
    freeze_override_in(&APP_CONFIG_DIR_OVERRIDE, &configured);
    configured
}

fn freeze_override_in(cell: &OnceLock<Option<PathBuf>>, configured: &ConfiguredOverride) {
    let _ = cell.set(configured.effective());
}

/// 写入 app_config_dir 到 Tauri Store。
///
/// 只持久化配置，不改变本次会话生效的目录（需重启后生效）。
pub fn set_app_config_dir_to_store(
    app: &tauri::AppHandle,
    path: Option<&str>,
) -> Result<(), AppError> {
    let store = app
        .store_builder("app_paths.json")
        .build()
        .map_err(|e| AppError::Message(format!("创建 Store 失败: {e}")))?;

    match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(trimmed) => {
            store.set(STORE_KEY_APP_CONFIG_DIR, Value::String(trimmed.to_string()));
            log::info!("已将 app_config_dir 写入 Store（重启后生效）: {trimmed}");
        }
        None => {
            store.delete(STORE_KEY_APP_CONFIG_DIR);
            log::info!("已从 Store 中删除 app_config_dir 配置（重启后生效）");
        }
    }

    store
        .save()
        .map_err(|e| AppError::Message(format!("保存 Store 失败: {e}")))?;
    Ok(())
}

/// 解析路径，支持 ~ 开头的相对路径
fn resolve_path(raw: &str) -> PathBuf {
    crate::config::resolve_home_relative_path(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_configured_override_reports_missing_dir_instead_of_dropping_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("not-mounted");

        assert_eq!(
            parse_configured_override(Some(Value::String(
                dir.path().to_string_lossy().to_string()
            ))),
            ConfiguredOverride::Present(dir.path().to_path_buf())
        );
        let parsed =
            parse_configured_override(Some(Value::String(missing.to_string_lossy().to_string())));
        assert_eq!(parsed, ConfiguredOverride::Missing(missing.clone()));
        // 缺失的目录仍被报告为“已配置”，前端保存时不会把它当成未配置而删除
        assert_eq!(parsed.configured_path(), Some(&missing));
        assert_eq!(parsed.effective(), None);
        assert_eq!(
            parse_configured_override(Some(Value::String("  ".into()))),
            ConfiguredOverride::None
        );
        // 类型不对的值不生效，但原因随结果返回，由 bootstrap 在日志就绪后记录
        let wrong_type = parse_configured_override(Some(Value::Bool(true)));
        let ConfiguredOverride::Unreadable(reason) = &wrong_type else {
            panic!("{wrong_type:?}");
        };
        assert!(reason.contains(STORE_KEY_APP_CONFIG_DIR), "{reason}");
        assert_eq!(wrong_type.configured_path(), None);
        assert_eq!(wrong_type.effective(), None);
        assert_eq!(parse_configured_override(None), ConfiguredOverride::None);
    }

    #[test]
    fn effective_override_is_frozen_after_bootstrap() {
        let cell: OnceLock<Option<PathBuf>> = OnceLock::new();
        let first = tempfile::tempdir().expect("tempdir");
        let second = tempfile::tempdir().expect("tempdir");

        freeze_override_in(&cell, &ConfiguredOverride::Present(first.path().into()));
        // 之后的 Store 变化（setter 写入新目录 / 清空 / 目录缺失）都不会改变生效值
        freeze_override_in(&cell, &ConfiguredOverride::Present(second.path().into()));
        freeze_override_in(&cell, &ConfiguredOverride::None);
        freeze_override_in(&cell, &ConfiguredOverride::Missing(second.path().into()));

        assert_eq!(cell.get().cloned().flatten(), Some(first.path().into()));
    }
}

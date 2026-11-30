use serde_json::Value;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use tauri_plugin_store::StoreExt;

use crate::error::AppError;

/// Store 中的键名
const STORE_KEY_APP_CONFIG_DIR: &str = "app_config_dir_override";

/// 缓存当前的 app_config_dir 覆盖路径，避免存储 AppHandle
static APP_CONFIG_DIR_OVERRIDE: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

fn override_cache() -> &'static RwLock<Option<PathBuf>> {
    APP_CONFIG_DIR_OVERRIDE.get_or_init(|| RwLock::new(None))
}

fn update_cached_override(value: Option<PathBuf>) {
    if let Ok(mut guard) = override_cache().write() {
        *guard = value;
    }
}

/// 获取缓存中的 app_config_dir 覆盖路径
pub fn get_app_config_dir_override() -> Option<PathBuf> {
    override_cache().read().ok()?.clone()
}

fn read_override_from_store(app: &tauri::AppHandle) -> Option<PathBuf> {
    let store = match app.store_builder("app_paths.json").build() {
        Ok(store) => store,
        Err(e) => {
            log::warn!("无法创建 Store: {e}");
            return None;
        }
    };

    match store.get(STORE_KEY_APP_CONFIG_DIR) {
        Some(Value::String(path_str)) => {
            let path_str = path_str.trim();
            if path_str.is_empty() {
                return None;
            }

            let path = resolve_path(path_str);

            if !path.exists() {
                log::warn!(
                    "Store 中配置的 app_config_dir 不存在: {path:?}\n\
                     将使用默认路径。"
                );
                return None;
            }

            log::info!("使用 Store 中的 app_config_dir: {path:?}");
            Some(path)
        }
        Some(_) => {
            log::warn!("Store 中的 {STORE_KEY_APP_CONFIG_DIR} 类型不正确，应为字符串");
            None
        }
        None => None,
    }
}

/// 从 Store 刷新 app_config_dir 覆盖值并更新缓存
pub fn refresh_app_config_dir_override(app: &tauri::AppHandle) -> Option<PathBuf> {
    let value = read_override_from_store(app);
    update_cached_override(value.clone());
    value
}

/// 写入 app_config_dir 到 Tauri Store
pub fn set_app_config_dir_to_store(
    app: &tauri::AppHandle,
    path: Option<&str>,
) -> Result<(), AppError> {
    let store = app
        .store_builder("app_paths.json")
        .build()
        .map_err(|e| AppError::Message(format!("创建 Store 失败: {e}")))?;

    match path {
        Some(p) => {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                validate_override_dir(&resolve_path(trimmed))?;
                store.set(STORE_KEY_APP_CONFIG_DIR, Value::String(trimmed.to_string()));
                log::info!("已将 app_config_dir 写入 Store: {trimmed}");
            } else {
                store.delete(STORE_KEY_APP_CONFIG_DIR);
                log::info!("已从 Store 中删除 app_config_dir 配置");
            }
        }
        None => {
            store.delete(STORE_KEY_APP_CONFIG_DIR);
            log::info!("已从 Store 中删除 app_config_dir 配置");
        }
    }

    store
        .save()
        .map_err(|e| AppError::Message(format!("保存 Store 失败: {e}")))?;

    // 不在运行中切换（SET-02）：数据库连接仍指向旧目录，若此刻刷新缓存，
    // 后续备份、导入、日志会写到新目录，与实际打开的数据库分离。新路径在重启后生效
    // （前端在修改该项后会提示重启）。
    log::info!("app_config_dir 覆盖已保存，将在重启后生效");
    Ok(())
}

/// 覆盖目录必须已存在、是目录且可写（SET-02），否则重启后会静默回落到默认目录。
fn validate_override_dir(dir: &std::path::Path) -> Result<(), AppError> {
    if !dir.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "配置目录不存在或不是文件夹: {}",
            dir.display()
        )));
    }
    let probe = dir.join(format!(".cc-switch-write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok")
        .map_err(|e| AppError::InvalidInput(format!("配置目录不可写: {} ({e})", dir.display())))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// 把当前数据复制到新的配置目录（SET-02）：用 SQLite 在线备份生成一致的
/// `cc-switch.db`，并复制 Skills 存储目录。目标已有数据库时不覆盖。
///
/// 返回复制的条目名（如 `cc-switch.db`、`skills`）。
pub fn copy_app_data_to_dir(
    db: &crate::database::Database,
    raw_target: &str,
) -> Result<Vec<String>, AppError> {
    let target = resolve_path(raw_target.trim());
    validate_override_dir(&target)?;
    let current = crate::config::get_app_config_dir();
    if target.canonicalize().ok() == current.canonicalize().ok() {
        return Err(AppError::InvalidInput(
            "目标目录就是当前配置目录".to_string(),
        ));
    }
    let target_db = target.join("cc-switch.db");
    if target_db.exists() {
        return Err(AppError::InvalidInput(format!(
            "目标目录已有数据库，未覆盖: {}",
            target_db.display()
        )));
    }

    let mut copied = Vec::new();
    db.copy_database_to(&target_db)?;
    copied.push("cc-switch.db".to_string());

    let skills = current.join("skills");
    if skills.is_dir() && !target.join("skills").exists() {
        copy_dir_recursive(&skills, &target.join("skills"))?;
        copied.push("skills".to_string());
    }
    Ok(copied)
}

fn copy_dir_recursive(from: &std::path::Path, to: &std::path::Path) -> Result<(), AppError> {
    std::fs::create_dir_all(to).map_err(|e| AppError::io(to, e))?;
    for entry in std::fs::read_dir(from).map_err(|e| AppError::io(from, e))? {
        let entry = entry.map_err(|e| AppError::io(from, e))?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let file_type = entry.file_type().map_err(|e| AppError::io(&src, e))?;
        if file_type.is_dir() {
            copy_dir_recursive(&src, &dst)?;
        } else if file_type.is_file() {
            std::fs::copy(&src, &dst).map_err(|e| AppError::io(&src, e))?;
        }
    }
    Ok(())
}

/// 解析路径，支持 ~ 开头的相对路径
fn resolve_path(raw: &str) -> PathBuf {
    if raw == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    } else if let Some(stripped) = raw.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(stripped);
        }
    } else if let Some(stripped) = raw.strip_prefix("~\\") {
        if let Some(home) = dirs::home_dir() {
            return home.join(stripped);
        }
    }

    PathBuf::from(raw)
}

/// 从旧的 settings.json 迁移 app_config_dir 到 Store
pub fn migrate_app_config_dir_from_settings(app: &tauri::AppHandle) -> Result<(), AppError> {
    // app_config_dir 已从 settings.json 移除，此函数保留但不再执行迁移
    // 如果用户在旧版本设置过 app_config_dir，需要在 Store 中手动配置
    log::info!("app_config_dir 迁移功能已移除，请在设置中重新配置");

    let _ = refresh_app_config_dir_override(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn override_dir_must_exist_and_be_writable() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::validate_override_dir(dir.path()).is_ok());
        assert!(super::validate_override_dir(&dir.path().join("missing")).is_err());
        let file = dir.path().join("a-file");
        std::fs::write(&file, b"x").unwrap();
        assert!(super::validate_override_dir(&file).is_err());
        // The probe file is cleaned up.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    #[serial_test::serial]
    fn copy_app_data_creates_a_db_and_refuses_to_overwrite() {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let db = crate::database::Database::memory().unwrap();
        let target = tempfile::tempdir().unwrap();
        let copied = super::copy_app_data_to_dir(&db, target.path().to_str().unwrap()).unwrap();
        assert!(copied.contains(&"cc-switch.db".to_string()));
        assert!(target.path().join("cc-switch.db").exists());
        // 已有数据库：不覆盖
        assert!(super::copy_app_data_to_dir(&db, target.path().to_str().unwrap()).is_err());

        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

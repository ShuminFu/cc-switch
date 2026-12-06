use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri_plugin_store::StoreExt;

use crate::error::AppError;

/// Store 中的键名
const STORE_KEY_APP_CONFIG_DIR: &str = "app_config_dir_override";

/// 本次会话生效的 app_config_dir 覆盖值。
///
/// 只在启动阶段写入一次（首次写入生效），之后整个会话保持不变：
/// 已打开的 SQLite 连接、备份、Skills 等都基于同一个目录，避免“稍后重启”
/// 期间修改设置导致不同模块指向不同目录。新目录在重启后才生效。
struct SessionDir {
    cell: OnceLock<Option<PathBuf>>,
}

impl SessionDir {
    const fn new() -> Self {
        Self {
            cell: OnceLock::new(),
        }
    }

    /// 写入会话值；返回 `false` 表示已被初始化过（本次写入被忽略）。
    fn init(&self, value: Option<PathBuf>) -> bool {
        self.cell.set(value).is_ok()
    }

    /// 未初始化与“无覆盖”行为完全一致，均返回 `None`。
    fn get(&self) -> Option<PathBuf> {
        self.cell.get().cloned().flatten()
    }
}

static SESSION_APP_CONFIG_DIR: SessionDir = SessionDir::new();

/// 初始化本次会话的 app_config_dir 覆盖值（仅在启动 setup 中调用一次）。
///
/// 首次调用生效，后续调用记录警告并被忽略。
pub fn init_session_app_config_dir(value: Option<PathBuf>) {
    if !SESSION_APP_CONFIG_DIR.init(value) {
        log::warn!("app_config_dir 会话值已初始化，忽略重复设置");
    }
}

#[cfg(test)]
thread_local! {
    /// Test-only per-thread override. The session value above is write-once for
    /// the whole process, so tests that need a custom app_config_dir set it here
    /// instead; it is only visible to the thread that set it.
    static TEST_APP_CONFIG_DIR_OVERRIDE: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Test-only: set (or clear) the app_config_dir override seen by the current thread.
#[cfg(all(test, unix))]
pub(crate) fn set_app_config_dir_override_for_test(value: Option<PathBuf>) {
    TEST_APP_CONFIG_DIR_OVERRIDE.with(|cell| *cell.borrow_mut() = value);
}

/// 获取本次会话生效的 app_config_dir 覆盖路径
pub fn get_app_config_dir_override() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(path) = TEST_APP_CONFIG_DIR_OVERRIDE.with(|cell| cell.borrow().clone()) {
        return Some(path);
    }
    SESSION_APP_CONFIG_DIR.get()
}

/// 将 Store 中的原始值规范化为字符串：去除首尾空白，空串视为未配置；
/// 非字符串类型记录警告并视为未配置。不做路径展开或存在性检查。
fn stored_dir_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            log::warn!("Store 中的 {STORE_KEY_APP_CONFIG_DIR} 类型不正确，应为字符串");
            None
        }
        None => None,
    }
}

/// 读取 Store 中保存的 app_config_dir 原始字符串（不展开 `~`，不检查是否存在）。
///
/// 设置页展示/回写的是这个原始值：即使目录暂时不可用（如外接盘未挂载），
/// 保存无关设置时也会原样写回，而不会误删用户的覆盖配置。
pub fn read_stored_app_config_dir(app: &tauri::AppHandle) -> Option<String> {
    let store = match app.store_builder("app_paths.json").build() {
        Ok(store) => store,
        Err(e) => {
            log::warn!("无法创建 Store: {e}");
            return None;
        }
    };

    stored_dir_string(store.get(STORE_KEY_APP_CONFIG_DIR).as_ref())
}

/// 启动时对 Store 中 app_config_dir 覆盖配置的判定结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverrideLookup {
    /// 未配置（或为空串/类型不正确），使用默认目录
    NotConfigured,
    /// 已配置且目录存在
    Available(PathBuf),
    /// 已配置但目录不存在（如外接盘/网络盘尚未挂载）
    Missing(PathBuf),
}

/// 纯函数：根据 Store 中的原始字符串与存在性检查判定覆盖配置的状态（`~` 会被展开）。
fn classify_override(stored: Option<&str>, exists: impl Fn(&Path) -> bool) -> OverrideLookup {
    let Some(raw) = stored.map(str::trim).filter(|s| !s.is_empty()) else {
        return OverrideLookup::NotConfigured;
    };

    let path = resolve_path(raw);
    if exists(&path) {
        OverrideLookup::Available(path)
    } else {
        OverrideLookup::Missing(path)
    }
}

/// 读取并判定 Store 中的 app_config_dir 覆盖配置（展开 `~` 并检查目录是否存在）。
pub fn lookup_stored_app_config_dir(app: &tauri::AppHandle) -> OverrideLookup {
    classify_override(read_stored_app_config_dir(app).as_deref(), |p| p.exists())
}

/// 写入 app_config_dir 到 Tauri Store
///
/// 只负责持久化，不会改变本次会话生效的目录（重启后生效）。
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

    Ok(())
}

/// 解析路径，支持 ~ 开头的相对路径
fn resolve_path(raw: &str) -> PathBuf {
    resolve_path_in(raw, dirs::home_dir().as_deref())
}

fn resolve_path_in(raw: &str, home: Option<&Path>) -> PathBuf {
    if let Some(home) = home {
        if raw == "~" {
            return home.to_path_buf();
        } else if let Some(stripped) = raw.strip_prefix("~/") {
            return home.join(stripped);
        } else if let Some(stripped) = raw.strip_prefix("~\\") {
            return home.join(stripped);
        }
    }

    PathBuf::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn session_dir_first_set_wins() {
        let session = SessionDir::new();
        assert_eq!(
            session.get(),
            None,
            "uninitialized behaves like no override"
        );

        assert!(session.init(Some(PathBuf::from("/first"))));
        assert!(!session.init(Some(PathBuf::from("/second"))));
        assert!(!session.init(None));
        assert_eq!(session.get(), Some(PathBuf::from("/first")));

        let unset = SessionDir::new();
        assert!(unset.init(None));
        assert!(!unset.init(Some(PathBuf::from("/later"))));
        assert_eq!(unset.get(), None);
    }

    #[test]
    fn stored_dir_string_trims_and_rejects_empty() {
        assert_eq!(
            stored_dir_string(Some(&json!("  /data/cc  "))),
            Some("/data/cc".to_string())
        );
        assert_eq!(stored_dir_string(Some(&json!(""))), None);
        assert_eq!(stored_dir_string(Some(&json!("   \t\n"))), None);
        assert_eq!(stored_dir_string(None), None);
    }

    #[test]
    fn stored_dir_string_rejects_non_string() {
        assert_eq!(stored_dir_string(Some(&json!(42))), None);
        assert_eq!(stored_dir_string(Some(&json!(true))), None);
        assert_eq!(stored_dir_string(Some(&json!(null))), None);
        assert_eq!(stored_dir_string(Some(&json!(["/data"]))), None);
        assert_eq!(stored_dir_string(Some(&json!({ "path": "/data" }))), None);
    }

    #[test]
    fn stored_dir_string_keeps_tilde_and_missing_paths() {
        assert_eq!(
            stored_dir_string(Some(&json!("~/data"))),
            Some("~/data".to_string())
        );
        let missing = "/definitely/not/an/existing/cc-switch/dir";
        assert!(!Path::new(missing).exists());
        assert_eq!(
            stored_dir_string(Some(&json!(missing))),
            Some(missing.to_string())
        );
    }

    #[test]
    fn classify_not_configured_for_none_or_blank() {
        let never_called = |_: &Path| -> bool { panic!("exists must not be called") };
        assert_eq!(
            classify_override(None, never_called),
            OverrideLookup::NotConfigured
        );
        assert_eq!(
            classify_override(Some(""), never_called),
            OverrideLookup::NotConfigured
        );
        assert_eq!(
            classify_override(Some("  \t "), never_called),
            OverrideLookup::NotConfigured
        );
    }

    #[test]
    fn classify_missing_for_nonexistent_path() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().to_path_buf();
        drop(dir);
        assert!(!path.exists());

        let raw = path.to_string_lossy().to_string();
        assert_eq!(
            classify_override(Some(&raw), |p| p.exists()),
            OverrideLookup::Missing(path)
        );
    }

    #[test]
    fn classify_available_for_existing_dir() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let raw = format!("  {}  ", dir.path().display());
        assert_eq!(
            classify_override(Some(&raw), |p| p.exists()),
            OverrideLookup::Available(dir.path().to_path_buf())
        );
    }

    #[test]
    fn classify_expands_tilde() {
        let asked = std::cell::RefCell::new(Vec::<PathBuf>::new());
        let result = classify_override(Some("~/cc-data"), |p| {
            asked.borrow_mut().push(p.to_path_buf());
            false
        });

        let asked = asked.into_inner();
        assert_eq!(asked.len(), 1, "exists is checked exactly once");
        let checked = &asked[0];
        assert!(
            !checked.to_string_lossy().starts_with('~'),
            "tilde must be expanded before the existence check: {checked:?}"
        );
        assert!(checked.ends_with("cc-data"));
        assert_eq!(result, OverrideLookup::Missing(checked.clone()));
    }

    #[test]
    fn resolve_path_cases() {
        let home = Path::new("/home/tester");
        assert_eq!(resolve_path_in("~", Some(home)), home.to_path_buf());
        assert_eq!(resolve_path_in("~/x", Some(home)), home.join("x"));
        assert_eq!(resolve_path_in("~\\x", Some(home)), home.join("x"));
        assert_eq!(
            resolve_path_in("/abs/dir", Some(home)),
            PathBuf::from("/abs/dir")
        );
        // `~user` 形式不展开
        assert_eq!(
            resolve_path_in("~other", Some(home)),
            PathBuf::from("~other")
        );
        // 无法获取主目录时原样返回
        assert_eq!(resolve_path_in("~/x", None), PathBuf::from("~/x"));
    }
}

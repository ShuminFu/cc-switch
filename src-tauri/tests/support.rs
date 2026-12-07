use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use cc_switch_lib::{update_settings, AppSettings, AppState, Database, MultiAppConfig};

/// 为测试设置隔离的 HOME 目录，避免污染真实用户数据。
///
/// 目录名带上当前进程 PID：每个测试进程首次调用时都会清空自己的 HOME，
/// 共用固定路径会让并发运行的测试进程互相删掉对方正在使用的目录。
pub fn ensure_test_home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let base = std::env::temp_dir().join(format!("cc-switch-test-home-{}", std::process::id()));
        if base.exists() {
            let _ = std::fs::remove_dir_all(&base);
        }
        std::fs::create_dir_all(&base).expect("create test home");
        // Windows 上 `dirs::home_dir()` 不受 HOME/USERPROFILE 影响（走 Known Folder API），
        // 用 CC_SWITCH_TEST_HOME 显式覆盖，以确保测试不会污染真实用户目录。
        std::env::set_var("CC_SWITCH_TEST_HOME", &base);
        std::env::set_var("HOME", &base);
        #[cfg(windows)]
        std::env::set_var("USERPROFILE", &base);
        for var in REDIRECTING_ENV_VARS {
            std::env::remove_var(var);
        }
        base
    })
    .as_path()
}

/// 会把应用目录重定向到 HOME 之外的环境变量，`ensure_test_home()` 会将其清除
/// （与 lib 单测中 hermes_config 的 `with_test_home` 一致）。
/// Windows 上 Hermes 默认目录取自 `%LOCALAPPDATA%`，清除后回退到 HOME 下的 `AppData\Local`。
pub const REDIRECTING_ENV_VARS: &[&str] = &[
    "HERMES_HOME",
    "OPENCODE_DB",
    "XDG_DATA_HOME",
    #[cfg(windows)]
    "LOCALAPPDATA",
];

/// 清理测试目录中生成的配置文件与缓存。
pub fn reset_test_fs() {
    let home = ensure_test_home();
    for sub in [
        ".agents",
        ".claude",
        ".codex",
        ".cc-switch",
        ".gemini",
        ".grok",
        ".config",
        ".openclaw",
        ".hermes",
        ".local",
        "profiles",
        #[cfg(windows)]
        "AppData",
    ] {
        let path = home.join(sub);
        if path.exists() {
            if let Err(err) = std::fs::remove_dir_all(&path) {
                eprintln!("failed to clean {}: {}", path.display(), err);
            }
        }
    }
    let claude_json = home.join(".claude.json");
    if claude_json.exists() {
        let _ = std::fs::remove_file(&claude_json);
    }

    // 重置内存中的设置缓存，确保测试环境不受上一次调用影响
    let _ = update_settings(AppSettings::default());
}

#[allow(dead_code)]
pub fn enable_codex_official_auth_preservation() {
    update_settings(AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");
}

/// 串行化访问共享测试 HOME 目录的锁。
///
/// 与普通 `Mutex` 不同：某个测试持锁期间 panic 后，后续测试仍能正常拿到锁，
/// 而不是全部以 `PoisonError` 失败、把真正的失败淹没在连锁失败中。
/// 忽略中毒状态是安全的：锁本身不保护任何数据，每个测试拿到锁后都会调用
/// `reset_test_fs()` 重置测试 HOME 与设置缓存，不依赖上一个测试留下的状态。
pub struct TestMutex(Mutex<()>);

impl TestMutex {
    /// 获取锁；若上一个持锁的测试 panic 导致锁中毒，则直接恢复。
    ///
    /// 返回 `Result` 只为兼容现有的 `.lock().expect(..)` 调用，永远不会是 `Err`。
    pub fn lock(&self) -> Result<MutexGuard<'_, ()>, Infallible> {
        Ok(self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// 全局互斥锁，避免多测试并发写入相同的 HOME 目录。
pub fn test_mutex() -> &'static TestMutex {
    static MUTEX: OnceLock<TestMutex> = OnceLock::new();
    MUTEX.get_or_init(|| TestMutex(Mutex::new(())))
}

/// 创建测试用的 AppState，包含一个空的数据库
#[allow(dead_code)]
pub fn create_test_state() -> Result<AppState, Box<dyn std::error::Error>> {
    let db = Arc::new(Database::init()?);
    Ok(AppState::new(db))
}

/// 创建测试用的 AppState，并从 MultiAppConfig 迁移数据
#[allow(dead_code)]
pub fn create_test_state_with_config(
    config: &MultiAppConfig,
) -> Result<AppState, Box<dyn std::error::Error>> {
    let db = Arc::new(Database::init()?);
    db.migrate_from_json(config)?;
    Ok(AppState::new(db))
}

//! Database bootstrap: legacy config.json migration, the schema-version
//! preflight, and opening the database (with retry dialogs).
//!
//! The steps take their paths and the "retry?" decision as arguments so they
//! can be tested against a temporary HOME without a Tauri app.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;

use crate::app_config::MultiAppConfig;
use crate::database::Database;

/// The user chose "Exit" in a startup error dialog.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UserExit;

/// Database and legacy config locations inside the app config dir.
pub(crate) struct DbPaths {
    pub db: PathBuf,
    pub legacy_json: PathBuf,
}

impl DbPaths {
    pub(crate) fn in_app_config_dir() -> Self {
        let app_config_dir = crate::config::get_app_config_dir();
        Self {
            db: app_config_dir.join("cc-switch.db"),
            legacy_json: app_config_dir.join("config.json"),
        }
    }
}

/// Open the database for this session.
///
/// Returns `None` when the database was written by a newer app version: the
/// recovery screen is shown instead and nothing may touch the database.
pub(crate) fn init(app: &tauri::App) -> Option<Arc<Database>> {
    let paths = DbPaths::in_app_config_dir();
    let handle = app.handle();

    let migration_config = load_legacy_config(&paths, |e| {
        crate::bootstrap::dialogs::show_migration_error_dialog(handle, e)
    })
    .unwrap_or_else(|UserExit| exit_on_user_request());

    if version_too_new(&paths.db) {
        // 主窗口默认 visible:false，恢复界面必须强制显示
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
        return None;
    }

    let db = open_database(|e| {
        crate::bootstrap::dialogs::show_database_init_error_dialog(handle, &paths.db, e)
    })
    .unwrap_or_else(|UserExit| exit_on_user_request());

    if let Some(config) = migration_config {
        migrate_legacy_config(&db, &config, &paths.legacy_json);
    }
    Some(db)
}

fn exit_on_user_request() -> ! {
    log::info!("用户选择退出程序");
    std::process::exit(1);
}

/// 如果需要迁移，先验证 config.json 是否可以加载（在创建数据库之前）。
/// 这样如果加载失败用户选择退出，数据库文件还没被创建，下次可以正常重试。
///
/// `retry(error)` decides whether to try again after a load failure.
pub(crate) fn load_legacy_config(
    paths: &DbPaths,
    mut retry: impl FnMut(&str) -> bool,
) -> Result<Option<MultiAppConfig>, UserExit> {
    if paths.db.exists() || !paths.legacy_json.exists() {
        return Ok(None);
    }
    log::info!("检测到旧版配置文件，验证配置文件...");

    // 循环：支持用户重试加载配置文件
    loop {
        match MultiAppConfig::load() {
            Ok(config) => {
                log::info!("✓ 配置文件加载成功");
                return Ok(Some(config));
            }
            Err(e) => {
                log::error!("加载旧配置文件失败: {e}");
                // 弹出系统对话框让用户选择（退出时数据库还没创建，下次启动可以重试）
                if !retry(&e.to_string()) {
                    return Err(UserExit);
                }
                log::info!("用户选择重试加载配置文件");
            }
        }
    }
}

/// 预检：数据库版本过新时，必须先于任何 schema 写操作（create_tables 内含
/// DROP/ALTER 等 DDL）进入恢复界面，避免旧应用对读不懂的更新版 DB 落写。
///
/// Returns `true` (and records the init error for the recovery screen) when the
/// stored schema version is newer than this build supports.
pub(crate) fn version_too_new(db_path: &Path) -> bool {
    match Database::stored_user_version_exceeds_supported(db_path) {
        Ok(Some(version)) => {
            log::warn!("数据库版本过新（v{version}），引导用户在应用内升级应用");
            crate::init_status::set_init_error(crate::init_status::InitErrorPayload {
                path: db_path.display().to_string(),
                error: format!(
                    "数据库版本过新（{version}），当前应用仅支持 {}，请升级应用后再尝试。",
                    crate::database::SCHEMA_VERSION
                ),
                kind: Some("db_version_too_new".to_string()),
                db_version: Some(version),
                supported_version: Some(crate::database::SCHEMA_VERSION),
            });
            true
        }
        Ok(None) => false,
        Err(e) => {
            log::warn!("预检数据库版本失败，继续正常初始化流程: {e}");
            false
        }
    }
}

/// 创建数据库（包含 Schema 迁移）。
///
/// 说明：从 v3.8.* 升级的用户通常会走到这里的 SQLite schema 迁移，
/// 若迁移失败（数据库损坏/权限不足/user_version 过新等），需要给用户明确提示，
/// 否则表现可能只是“应用打不开/闪退”。`retry(error)` 决定是否重试。
pub(crate) fn open_database(
    mut retry: impl FnMut(&str) -> bool,
) -> Result<Arc<Database>, UserExit> {
    loop {
        match Database::init() {
            Ok(db) => return Ok(Arc::new(db)),
            Err(e) => {
                log::error!("Failed to init database: {e}");
                if !retry(&e.to_string()) {
                    return Err(UserExit);
                }
                log::info!("用户选择重试初始化数据库");
            }
        }
    }
}

/// 执行预加载配置的迁移，成功后把 config.json 归档为 config.json.migrated。
pub(crate) fn migrate_legacy_config(db: &Database, config: &MultiAppConfig, json_path: &Path) {
    log::info!("开始执行数据迁移...");

    match db.migrate_from_json(config) {
        Ok(_) => {
            log::info!("✓ 配置迁移成功");
            // 标记迁移成功，供前端显示 Toast
            crate::init_status::set_migration_success();
            // 归档旧配置文件（重命名而非删除，便于用户恢复）
            let archive_path = json_path.with_extension("json.migrated");
            if let Err(e) = std::fs::rename(json_path, &archive_path) {
                log::warn!("归档旧配置文件失败: {e}");
            } else {
                log::info!("✓ 旧配置已归档为 config.json.migrated");
            }
        }
        Err(e) => {
            // 配置加载成功但迁移失败的情况极少（磁盘满等），仅记录日志
            log::error!("配置迁移失败: {e}，将从现有配置导入");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestHome;
    use serial_test::serial;

    #[test]
    #[serial]
    fn fresh_home_opens_database_without_legacy_migration() {
        let _home = TestHome::new();
        let paths = DbPaths::in_app_config_dir();

        let legacy = load_legacy_config(&paths, |_| panic!("no dialog expected")).unwrap();
        assert!(legacy.is_none());
        assert!(!version_too_new(&paths.db));
        let db = open_database(|_| panic!("no dialog expected")).unwrap();
        assert!(paths.db.exists());
        assert!(db.is_mcp_table_empty().unwrap());
    }

    #[test]
    #[serial]
    fn legacy_config_json_is_migrated_and_archived() {
        let _home = TestHome::new();
        let paths = DbPaths::in_app_config_dir();
        std::fs::create_dir_all(paths.legacy_json.parent().unwrap()).unwrap();
        std::fs::write(&paths.legacy_json, r#"{"version": 2}"#).unwrap();

        let config = load_legacy_config(&paths, |e| panic!("unexpected load error: {e}"))
            .unwrap()
            .expect("legacy config is loaded before the database exists");
        let db = open_database(|e| panic!("unexpected init error: {e}")).unwrap();
        migrate_legacy_config(&db, &config, &paths.legacy_json);

        assert!(!paths.legacy_json.exists());
        assert!(paths.legacy_json.with_extension("json.migrated").exists());
        assert!(crate::init_status::take_migration_success());
    }

    #[test]
    #[serial]
    fn unreadable_legacy_config_asks_and_exits_without_creating_database() {
        let _home = TestHome::new();
        let paths = DbPaths::in_app_config_dir();
        std::fs::create_dir_all(paths.legacy_json.parent().unwrap()).unwrap();
        std::fs::write(&paths.legacy_json, "{ not json").unwrap();

        let mut asked = 0;
        let result = load_legacy_config(&paths, |_| {
            asked += 1;
            asked < 2 // retry once, then exit
        });
        assert_eq!(result.unwrap_err(), UserExit);
        assert_eq!(asked, 2);
        assert!(
            !paths.db.exists(),
            "database must not be created before migration"
        );
    }

    #[test]
    #[serial]
    fn newer_schema_version_enters_recovery_before_any_write() {
        let _home = TestHome::new();
        let paths = DbPaths::in_app_config_dir();
        std::fs::create_dir_all(paths.db.parent().unwrap()).unwrap();
        {
            let conn = rusqlite::Connection::open(&paths.db).unwrap();
            conn.pragma_update(None, "user_version", crate::database::SCHEMA_VERSION + 1)
                .unwrap();
        }

        assert!(version_too_new(&paths.db));
        let payload = crate::init_status::get_init_error().expect("init error recorded");
        assert_eq!(payload.kind.as_deref(), Some("db_version_too_new"));
    }
}

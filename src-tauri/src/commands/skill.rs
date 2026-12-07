//! Skills 命令层
//!
//! v3.10.0+ 统一管理架构：
//! - 支持三应用开关（Claude/Codex/Gemini）
//! - SSOT 存储在 ~/.cc-switch/skills/

use crate::app_config::{AppType, InstalledSkill, UnmanagedSkill};
use crate::error::format_skill_error;
use crate::services::skill::{
    DiscoverableSkill, ImportSkillSelection, MigrationResult, Skill, SkillBackupEntry, SkillRepo,
    SkillService, SkillStorageLocation, SkillUninstallResult, SkillUpdateInfo,
    SkillsShSearchResult,
};
use crate::store::AppState;
use std::str::FromStr;
use std::sync::Arc;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

/// SkillService 状态包装
pub struct SkillServiceState(pub Arc<SkillService>);

/// 解析 app 参数为 AppType
fn parse_app_type(app: &str) -> Result<AppType, String> {
    AppType::from_str(app).map_err(|e| e.to_string())
}

/// 串行化改写 Skill 文件系统（SSOT 与各应用目录）的命令。
///
/// 这些命令在后台线程执行，不再被主线程隐式串行，因此用该锁保持互斥。
/// 使用 tokio Mutex 以异步方式等待，不占用线程、也不会中毒；
/// 网络型命令（安装/更新/检查更新）不持有它，避免长时间下载阻塞开关等操作。
static SKILL_FS_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 把 Skill 服务错误转换为返回前端的字符串，保留完整错误链。
///
/// `to_string()` 只输出最外层 context，会丢掉“移走旧 Skill 目录失败”等错误背后的
/// IO 原因，因此这里像 `{:#}` 一样用 ": " 拼接整条原因链。`AppError::Io`、
/// `ZipError::Io` 等错误的 Display 已包含其 source，紧随其后的相同文本会被跳过，
/// 避免同一原因出现两次。`format_skill_error` 生成的结构化错误没有原因链，
/// 输出的仍是同一个 JSON 字符串，前端照常解析。
fn skill_error_message(err: anyhow::Error) -> String {
    let mut message = String::new();
    let mut previous = String::new();
    for cause in err.chain() {
        let text = cause.to_string();
        if !previous.ends_with(&text) {
            if !message.is_empty() {
                message.push_str(": ");
            }
            message.push_str(&text);
        }
        previous = text;
    }
    message
}

/// 持有 [`SKILL_FS_LOCK`] 并在阻塞线程池中执行 Skill 文件系统操作，避免卡住 UI 线程。
async fn run_skill_fs_task<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    let _guard = SKILL_FS_LOCK.lock().await;
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| format!("Skill task failed to complete: {e}"))?
        .map_err(skill_error_message)
}

// ========== 统一管理命令 ==========

/// 获取所有已安装的 Skills
#[tauri::command]
pub fn get_installed_skills(app_state: State<'_, AppState>) -> Result<Vec<InstalledSkill>, String> {
    SkillService::get_all_installed(&app_state.db).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_skill_backups() -> Result<Vec<SkillBackupEntry>, String> {
    SkillService::list_backups().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_skill_backup(backup_id: String) -> Result<bool, String> {
    SkillService::delete_backup(&backup_id).map_err(|e| e.to_string())?;
    Ok(true)
}

/// 安装 Skill（新版统一安装）
///
/// 参数：
/// - skill: 从发现列表获取的技能信息
/// - current_app: 当前选中的应用，安装后默认启用该应用
#[tauri::command]
pub async fn install_skill_unified(
    skill: DiscoverableSkill,
    current_app: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, String> {
    let app_type = parse_app_type(&current_app)?;

    service
        .0
        .install(&app_state.db, &skill, &app_type)
        .await
        .map_err(skill_error_message)
}

/// 卸载 Skill（新版统一卸载）
#[tauri::command]
pub async fn uninstall_skill_unified(
    id: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUninstallResult, String> {
    let db = app_state.db.clone();
    run_skill_fs_task(move || SkillService::uninstall(&db, &id)).await
}

#[tauri::command]
pub async fn restore_skill_backup(
    backup_id: String,
    current_app: String,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, String> {
    let app_type = parse_app_type(&current_app)?;
    let db = app_state.db.clone();
    run_skill_fs_task(move || SkillService::restore_from_backup(&db, &backup_id, &app_type)).await
}

/// 切换 Skill 的应用启用状态
#[tauri::command]
pub async fn toggle_skill_app(
    id: String,
    app: String,
    enabled: bool,
    app_state: State<'_, AppState>,
) -> Result<bool, String> {
    let app_type = parse_app_type(&app)?;
    let db = app_state.db.clone();
    run_skill_fs_task(move || SkillService::toggle_app(&db, &id, &app_type, enabled)).await?;
    Ok(true)
}

/// 扫描未管理的 Skills
#[tauri::command]
pub async fn scan_unmanaged_skills(
    app_state: State<'_, AppState>,
) -> Result<Vec<UnmanagedSkill>, String> {
    let db = app_state.db.clone();
    run_skill_fs_task(move || SkillService::scan_unmanaged(&db)).await
}

/// 从应用目录导入 Skills
#[tauri::command]
pub async fn import_skills_from_apps(
    imports: Vec<ImportSkillSelection>,
    app_state: State<'_, AppState>,
) -> Result<Vec<InstalledSkill>, String> {
    let db = app_state.db.clone();
    run_skill_fs_task(move || SkillService::import_from_apps(&db, imports)).await
}

// ========== 发现功能命令 ==========

/// 发现可安装的 Skills（从仓库获取）
#[tauri::command]
pub async fn discover_available_skills(
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<DiscoverableSkill>, String> {
    let repos = app_state.db.get_skill_repos().map_err(|e| e.to_string())?;
    service
        .0
        .discover_available(repos)
        .await
        .map_err(|e| e.to_string())
}

/// 检查 Skills 更新
#[tauri::command]
pub async fn check_skill_updates(
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillUpdateInfo>, String> {
    service
        .0
        .check_updates(&app_state.db)
        .await
        .map_err(skill_error_message)
}

/// 更新单个 Skill
#[tauri::command]
pub async fn update_skill(
    id: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, String> {
    service
        .0
        .update_skill(&app_state.db, &id)
        .await
        .map_err(skill_error_message)
}

/// 迁移 Skill 存储位置
#[tauri::command]
pub async fn migrate_skill_storage(
    target: SkillStorageLocation,
    app_state: State<'_, AppState>,
) -> Result<MigrationResult, String> {
    let db = app_state.db.clone();
    run_skill_fs_task(move || SkillService::migrate_storage(&db, target)).await
}

/// 搜索 skills.sh 公共目录
#[tauri::command]
pub async fn search_skills_sh(
    query: String,
    limit: usize,
    offset: usize,
) -> Result<SkillsShSearchResult, String> {
    SkillService::search_skills_sh(&query, limit, offset)
        .await
        .map_err(|e| e.to_string())
}

// ========== 兼容旧 API 的命令 ==========

/// 获取技能列表（兼容旧 API）
#[tauri::command]
pub async fn get_skills(
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<Skill>, String> {
    let repos = app_state.db.get_skill_repos().map_err(|e| e.to_string())?;
    service
        .0
        .list_skills(repos, &app_state.db)
        .await
        .map_err(|e| e.to_string())
}

/// 获取指定应用的技能列表（兼容旧 API）
#[tauri::command]
pub async fn get_skills_for_app(
    app: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<Skill>, String> {
    // 新版本不再区分应用，统一返回所有技能
    let _ = parse_app_type(&app)?; // 验证 app 参数有效
    get_skills(service, app_state).await
}

/// 安装技能（兼容旧 API）
#[tauri::command]
pub async fn install_skill(
    directory: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<bool, String> {
    install_skill_for_app("claude".to_string(), directory, service, app_state).await
}

/// 安装指定应用的技能（兼容旧 API）
#[tauri::command]
pub async fn install_skill_for_app(
    app: String,
    directory: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<bool, String> {
    let app_type = parse_app_type(&app)?;

    // 先获取技能信息
    let repos = app_state.db.get_skill_repos().map_err(|e| e.to_string())?;
    let skills = service
        .0
        .discover_available(repos)
        .await
        .map_err(|e| e.to_string())?;

    let skill = skills
        .into_iter()
        .find(|s| {
            let install_name = std::path::Path::new(&s.directory)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| s.directory.clone());
            install_name.eq_ignore_ascii_case(&directory)
                || s.directory.eq_ignore_ascii_case(&directory)
        })
        .ok_or_else(|| {
            format_skill_error(
                "SKILL_NOT_FOUND",
                &[("directory", &directory)],
                Some("checkRepoUrl"),
            )
        })?;

    service
        .0
        .install(&app_state.db, &skill, &app_type)
        .await
        .map_err(skill_error_message)?;

    Ok(true)
}

/// 卸载技能（兼容旧 API）
#[tauri::command]
pub fn uninstall_skill(
    directory: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUninstallResult, String> {
    uninstall_skill_for_app("claude".to_string(), directory, app_state)
}

/// 卸载指定应用的技能（兼容旧 API）
#[tauri::command]
pub fn uninstall_skill_for_app(
    app: String,
    directory: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUninstallResult, String> {
    let _ = parse_app_type(&app)?; // 验证参数

    // 通过 directory 找到对应的 skill id
    let skills = SkillService::get_all_installed(&app_state.db).map_err(|e| e.to_string())?;

    let skill = skills
        .into_iter()
        .find(|s| s.directory.eq_ignore_ascii_case(&directory))
        .ok_or_else(|| format!("未找到已安装的 Skill: {directory}"))?;

    SkillService::uninstall(&app_state.db, &skill.id).map_err(|e| e.to_string())
}

// ========== 仓库管理命令 ==========

/// 获取技能仓库列表
#[tauri::command]
pub fn get_skill_repos(app_state: State<'_, AppState>) -> Result<Vec<SkillRepo>, String> {
    app_state.db.get_skill_repos().map_err(|e| e.to_string())
}

/// 添加技能仓库
#[tauri::command]
pub fn add_skill_repo(repo: SkillRepo, app_state: State<'_, AppState>) -> Result<bool, String> {
    app_state
        .db
        .save_skill_repo(&repo)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 删除技能仓库
#[tauri::command]
pub fn remove_skill_repo(
    owner: String,
    name: String,
    app_state: State<'_, AppState>,
) -> Result<bool, String> {
    app_state
        .db
        .delete_skill_repo(&owner, &name)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 从 ZIP 文件安装 Skills
#[tauri::command]
pub async fn install_skills_from_zip(
    file_path: String,
    current_app: String,
    app_state: State<'_, AppState>,
) -> Result<Vec<InstalledSkill>, String> {
    let app_type = parse_app_type(&current_app)?;
    let db = app_state.db.clone();

    run_skill_fs_task(move || {
        SkillService::install_from_zip(&db, std::path::Path::new(&file_path), &app_type)
    })
    .await
}

/// 导出 ZIP 时保存对话框的默认文件名：单个 Skill 用其目录名，多个用带日期的通用名。
fn default_export_file_name(directories: &[String], today: chrono::NaiveDate) -> String {
    match directories {
        [single] => format!("{single}.zip"),
        _ => format!("cc-switch-skills-{}.zip", today.format("%Y%m%d")),
    }
}

/// 将选中的 Skills 导出为 ZIP（可通过“从 ZIP 安装”重新导入）
///
/// 保存路径始终来自原生保存对话框，不接受前端传入；对话框取消时返回 `Ok(None)`。
/// 对话框在锁外等待用户选择，只有打包过程持有 [`SKILL_FS_LOCK`]。
#[tauri::command]
pub async fn export_skills_zip<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    directories: Vec<String>,
    app_state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let default_name = default_export_file_name(&directories, chrono::Local::now().date_naive());
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("ZIP", &["zip"])
            .set_file_name(&default_name)
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Export failed: {e}"))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .simplified()
        .into_path()
        .map_err(|e| format!("invalid save path: {e}"))?;

    let db = app_state.db.clone();
    let dest = path.clone();
    run_skill_fs_task(move || SkillService::export_to_zip(&db, &directories, &dest)).await?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::{default_export_file_name, run_skill_fs_task, skill_error_message, SKILL_FS_LOCK};
    use crate::error::format_skill_error;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    #[serial_test::serial]
    async fn skill_fs_lock_serializes_concurrent_tasks() {
        let guard = SKILL_FS_LOCK.lock().await;
        let ran = Arc::new(AtomicBool::new(false));
        let ran_bg = Arc::clone(&ran);

        let waiter = tokio::spawn(async move {
            run_skill_fs_task(move || {
                ran_bg.store(true, Ordering::SeqCst);
                Ok(42)
            })
            .await
        });

        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(
            !ran.load(Ordering::SeqCst),
            "task must wait while another holder owns the skill filesystem lock"
        );

        drop(guard);
        let result = tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("task should run after the lock is released")
            .expect("task should not panic");

        assert_eq!(result, Ok(42));
        assert!(ran.load(Ordering::SeqCst));
        assert!(
            SKILL_FS_LOCK.try_lock().is_ok(),
            "lock should be released once the task finishes"
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn run_skill_fs_task_maps_errors_to_strings() {
        let result: Result<(), String> =
            run_skill_fs_task(|| Err(anyhow::anyhow!("disk full"))).await;
        assert_eq!(result, Err("disk full".to_string()));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn run_skill_fs_task_keeps_error_cause() {
        let result: Result<(), String> = run_skill_fs_task(|| {
            let cause = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "file is locked");
            Err(anyhow::Error::from(cause).context("移走旧 Skill 目录失败"))
        })
        .await;
        assert_eq!(
            result,
            Err("移走旧 Skill 目录失败: file is locked".to_string())
        );
    }

    #[test]
    fn default_export_file_name_uses_skill_name_or_dated_name() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 3, 7).expect("valid date");
        assert_eq!(
            default_export_file_name(&["my-skill".to_string()], today),
            "my-skill.zip"
        );
        assert_eq!(
            default_export_file_name(&["a".to_string(), "b".to_string()], today),
            "cc-switch-skills-20260307.zip"
        );
    }

    #[test]
    fn skill_error_message_keeps_structured_errors_parseable() {
        let structured = format_skill_error(
            "SKILL_NOT_FOUND",
            &[("directory", "foo")],
            Some("checkRepoUrl"),
        );
        let message = skill_error_message(anyhow::anyhow!(structured.clone()));
        assert_eq!(message, structured);
        let parsed: serde_json::Value =
            serde_json::from_str(&message).expect("structured error stays JSON");
        assert_eq!(parsed["code"], "SKILL_NOT_FOUND");
    }

    /// Errors whose Display already embeds their source (AppError::Io, ZipError::Io)
    /// must not repeat the OS cause in the message.
    #[test]
    fn skill_error_message_does_not_repeat_embedded_causes() {
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access denied");
        let err = anyhow::Error::from(crate::error::AppError::io("/skills/foo", io_err))
            .context("迁移 Skill 失败");
        assert_eq!(
            skill_error_message(err),
            "迁移 Skill 失败: IO 错误: /skills/foo: access denied"
        );

        let zip_err = zip::result::ZipError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "truncated",
        ));
        let err = anyhow::Error::from(zip_err).context("Failed to read ZIP file: a.zip");
        assert_eq!(
            skill_error_message(err),
            "Failed to read ZIP file: a.zip: i/o error: truncated"
        );
    }
}

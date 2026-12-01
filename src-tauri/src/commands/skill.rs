//! Skills 命令层
//!
//! v3.10.0+ 统一管理架构：
//! - 支持三应用开关（Claude/Codex/Gemini）
//! - SSOT 存储在 ~/.cc-switch/skills/
use crate::error::AppError;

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

/// SkillService 状态包装
pub struct SkillServiceState(pub Arc<SkillService>);

/// 解析 app 参数为 AppType
fn parse_app_type(app: &str) -> Result<AppType, String> {
    AppType::from_str(app).map_err(|e| e.to_string())
}

// ========== 统一管理命令 ==========

/// 获取所有已安装的 Skills
#[tauri::command]
#[specta::specta]
pub fn get_installed_skills(
    app_state: State<'_, AppState>,
) -> Result<Vec<InstalledSkill>, AppError> {
    SkillService::get_all_installed(&app_state.db).map_err(AppError::from_anyhow_skill)
}

#[tauri::command]
#[specta::specta]
pub fn get_skill_backups() -> Result<Vec<SkillBackupEntry>, AppError> {
    SkillService::list_backups().map_err(AppError::from_anyhow_skill)
}

#[tauri::command]
#[specta::specta]
pub fn delete_skill_backup(backup_id: String) -> Result<bool, AppError> {
    SkillService::delete_backup(&backup_id).map_err(AppError::from_anyhow_skill)?;
    Ok(true)
}

/// 安装 Skill（新版统一安装）
///
/// 参数：
/// - skill: 从发现列表获取的技能信息
/// - current_app: 当前选中的应用，安装后默认启用该应用
#[tauri::command]
#[specta::specta]
pub async fn install_skill_unified(
    skill: DiscoverableSkill,
    current_app: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, AppError> {
    let app_type = parse_app_type(&current_app)?;

    service
        .0
        .install(&app_state.db, &skill, &app_type)
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 卸载 Skill（新版统一卸载）
#[tauri::command]
#[specta::specta]
pub fn uninstall_skill_unified(
    id: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUninstallResult, AppError> {
    SkillService::uninstall(&app_state.db, &id).map_err(AppError::from_anyhow_skill)
}

#[tauri::command]
#[specta::specta]
pub fn restore_skill_backup(
    backup_id: String,
    current_app: String,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, AppError> {
    let app_type = parse_app_type(&current_app)?;
    SkillService::restore_from_backup(&app_state.db, &backup_id, &app_type)
        .map_err(AppError::from_anyhow_skill)
}

/// 切换 Skill 的应用启用状态
#[tauri::command]
#[specta::specta]
pub fn toggle_skill_app(
    id: String,
    app: String,
    enabled: bool,
    app_state: State<'_, AppState>,
) -> Result<bool, AppError> {
    let app_type = parse_app_type(&app)?;
    SkillService::toggle_app(&app_state.db, &id, &app_type, enabled)
        .map_err(AppError::from_anyhow_skill)?;
    Ok(true)
}

/// 扫描未管理的 Skills
#[tauri::command]
#[specta::specta]
pub fn scan_unmanaged_skills(
    app_state: State<'_, AppState>,
) -> Result<Vec<UnmanagedSkill>, AppError> {
    SkillService::scan_unmanaged(&app_state.db).map_err(AppError::from_anyhow_skill)
}

/// 从应用目录导入 Skills
#[tauri::command]
#[specta::specta]
pub fn import_skills_from_apps(
    imports: Vec<ImportSkillSelection>,
    app_state: State<'_, AppState>,
) -> Result<Vec<InstalledSkill>, AppError> {
    SkillService::import_from_apps(&app_state.db, imports).map_err(AppError::from_anyhow_skill)
}

// ========== 发现功能命令 ==========

/// 发现可安装的 Skills（从仓库获取）
#[tauri::command]
#[specta::specta]
pub async fn discover_available_skills(
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<DiscoverableSkill>, AppError> {
    let repos = app_state.db.get_skill_repos().map_err(|e| e.to_string())?;
    service
        .0
        .discover_available(repos)
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 检查 Skills 更新
#[tauri::command]
#[specta::specta]
pub async fn check_skill_updates(
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<SkillUpdateInfo>, AppError> {
    service
        .0
        .check_updates(&app_state.db)
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 更新单个 Skill
#[tauri::command]
#[specta::specta]
pub async fn update_skill(
    id: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, AppError> {
    service
        .0
        .update_skill(&app_state.db, &id)
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 固定 Skill 到 tag / 提交 SHA（下载该版本），`git_ref` 为空时取消固定（SKILL-F1）
#[tauri::command]
#[specta::specta]
pub async fn set_skill_pin(
    id: String,
    git_ref: Option<String>,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<InstalledSkill, AppError> {
    service
        .0
        .set_skill_pin(&app_state.db, &id, git_ref.as_deref())
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 已安装提交之后触及该 Skill 的提交列表（SKILL-F1）
#[tauri::command]
#[specta::specta]
pub async fn get_skill_changelog(
    id: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<crate::services::skill::SkillChangelog, AppError> {
    service
        .0
        .changelog(&app_state.db, &id)
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 是否定时检查 Skill 更新（SKILL-F1）
#[tauri::command]
#[specta::specta]
pub fn get_skill_auto_check_updates(app_state: State<'_, AppState>) -> Result<bool, AppError> {
    app_state
        .db
        .get_bool_flag(crate::services::skill::versions::AUTO_CHECK_KEY)
}

/// 开启 / 关闭定时检查 Skill 更新（SKILL-F1）
#[tauri::command]
#[specta::specta]
pub fn set_skill_auto_check_updates(
    enabled: bool,
    app_state: State<'_, AppState>,
) -> Result<(), AppError> {
    app_state.db.set_setting(
        crate::services::skill::versions::AUTO_CHECK_KEY,
        if enabled { "true" } else { "false" },
    )
}

/// 私有技能仓库的 GitHub 令牌状态（不返回令牌本身，SKILL-F2）
#[tauri::command]
#[specta::specta]
pub fn get_skill_github_token_status(
    app_state: State<'_, AppState>,
) -> Result<crate::database::SkillTokenStatus, AppError> {
    app_state.db.skill_github_token_status()
}

/// 保存（开启钥匙串存储时存入系统钥匙串）或清除 GitHub 令牌（SKILL-F2）
#[tauri::command]
#[specta::specta]
pub fn set_skill_github_token(
    token: Option<String>,
    app_state: State<'_, AppState>,
) -> Result<(), AppError> {
    crate::services::skill::versions::set_github_token(&app_state.db, token.as_deref())
}

/// 迁移 Skill 存储位置
#[tauri::command]
#[specta::specta]
pub async fn migrate_skill_storage(
    target: SkillStorageLocation,
    app_state: State<'_, AppState>,
) -> Result<MigrationResult, AppError> {
    SkillService::migrate_storage(&app_state.db, target).map_err(AppError::from_anyhow_skill)
}

/// 搜索 skills.sh 公共目录
#[tauri::command]
#[specta::specta]
pub async fn search_skills_sh(
    query: String,
    limit: usize,
    offset: usize,
) -> Result<SkillsShSearchResult, AppError> {
    SkillService::search_skills_sh(&query, limit, offset)
        .await
        .map_err(AppError::from_anyhow_skill)
}

// ========== 兼容旧 API 的命令 ==========

/// 获取技能列表（兼容旧 API）
#[tauri::command]
#[specta::specta]
pub async fn get_skills(
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<Skill>, AppError> {
    let repos = app_state.db.get_skill_repos().map_err(|e| e.to_string())?;
    service
        .0
        .list_skills(repos, &app_state.db)
        .await
        .map_err(AppError::from_anyhow_skill)
}

/// 获取指定应用的技能列表（兼容旧 API）
#[tauri::command]
#[specta::specta]
pub async fn get_skills_for_app(
    app: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<Vec<Skill>, AppError> {
    // 新版本不再区分应用，统一返回所有技能
    let _ = parse_app_type(&app)?; // 验证 app 参数有效
    get_skills(service, app_state).await
}

/// 安装技能（兼容旧 API）
#[tauri::command]
#[specta::specta]
pub async fn install_skill(
    directory: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<bool, AppError> {
    install_skill_for_app("claude".to_string(), directory, service, app_state).await
}

/// 安装指定应用的技能（兼容旧 API）
#[tauri::command]
#[specta::specta]
pub async fn install_skill_for_app(
    app: String,
    directory: String,
    service: State<'_, SkillServiceState>,
    app_state: State<'_, AppState>,
) -> Result<bool, AppError> {
    let app_type = parse_app_type(&app)?;

    // 先获取技能信息
    let repos = app_state.db.get_skill_repos().map_err(|e| e.to_string())?;
    let skills = service
        .0
        .discover_available(repos)
        .await
        .map_err(AppError::from_anyhow_skill)?;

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
        .map_err(AppError::from_anyhow_skill)?;

    Ok(true)
}

/// 卸载技能（兼容旧 API）
#[tauri::command]
#[specta::specta]
pub fn uninstall_skill(
    directory: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUninstallResult, AppError> {
    uninstall_skill_for_app("claude".to_string(), directory, app_state)
}

/// 卸载指定应用的技能（兼容旧 API）
#[tauri::command]
#[specta::specta]
pub fn uninstall_skill_for_app(
    app: String,
    directory: String,
    app_state: State<'_, AppState>,
) -> Result<SkillUninstallResult, AppError> {
    let _ = parse_app_type(&app)?; // 验证参数

    // 通过 directory 找到对应的 skill id
    let skills =
        SkillService::get_all_installed(&app_state.db).map_err(AppError::from_anyhow_skill)?;

    let skill = skills
        .into_iter()
        .find(|s| s.directory.eq_ignore_ascii_case(&directory))
        .ok_or_else(|| format!("未找到已安装的 Skill: {directory}"))?;

    SkillService::uninstall(&app_state.db, &skill.id).map_err(AppError::from_anyhow_skill)
}

// ========== 仓库管理命令 ==========

/// 获取技能仓库列表
#[tauri::command]
#[specta::specta]
pub fn get_skill_repos(app_state: State<'_, AppState>) -> Result<Vec<SkillRepo>, AppError> {
    (app_state.db.get_skill_repos().map_err(|e| e.to_string())).map_err(AppError::from)
}

/// 添加技能仓库
#[tauri::command]
#[specta::specta]
pub fn add_skill_repo(repo: SkillRepo, app_state: State<'_, AppState>) -> Result<bool, AppError> {
    crate::services::skill::validate_skill_repo_identifiers(&repo.owner, &repo.name, &repo.branch)?;
    app_state
        .db
        .save_skill_repo(&repo)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 删除技能仓库
#[tauri::command]
#[specta::specta]
pub fn remove_skill_repo(
    owner: String,
    name: String,
    app_state: State<'_, AppState>,
) -> Result<bool, AppError> {
    app_state
        .db
        .delete_skill_repo(&owner, &name)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 从 ZIP 文件安装 Skills
#[tauri::command]
#[specta::specta]
pub fn install_skills_from_zip(
    file_path: String,
    current_app: String,
    app_state: State<'_, AppState>,
) -> Result<Vec<InstalledSkill>, AppError> {
    let app_type = parse_app_type(&current_app)?;
    let path = std::path::Path::new(&file_path);

    SkillService::install_from_zip(&app_state.db, path, &app_type)
        .map_err(AppError::from_anyhow_skill)
}

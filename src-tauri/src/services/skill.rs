//! Skills 服务层
//!
//! v3.10.0+ 统一管理架构：
//! - SSOT（单一事实源）：`~/.cc-switch/skills/`
//! - 安装时下载到 SSOT，按需同步到各应用目录
//! - 数据库存储安装记录和启用状态

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::panic::AssertUnwindSafe;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::time::timeout;

use crate::app_config::{AppType, InstalledSkill, SkillApps, UnmanagedSkill};
use crate::config::get_app_config_dir;
use crate::database::Database;
use crate::error::format_skill_error;
use crate::services::skill_archive;

pub(crate) mod ssot;

// ========== 数据结构 ==========

/// Skill 同步方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncMethod {
    /// 自动选择：优先 symlink，失败时回退到 copy
    #[default]
    Auto,
    /// 符号链接（推荐，节省磁盘空间）
    Symlink,
    /// 文件复制（兼容模式）
    Copy,
}

/// Skill 存储位置（SSOT 目录选择）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkillStorageLocation {
    /// CC Switch 管理目录 (~/.cc-switch/skills/)
    #[default]
    CcSwitch,
    /// Agent Skills 统一标准目录 (~/.agents/skills/)
    Unified,
}

/// 可发现的技能（来自仓库）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverableSkill {
    /// 唯一标识: "owner/name:directory"
    pub key: String,
    /// 显示名称 (从 SKILL.md 解析)
    pub name: String,
    /// 技能描述
    pub description: String,
    /// 目录名称 (安装路径的最后一段)
    pub directory: String,
    /// GitHub README URL
    #[serde(rename = "readmeUrl")]
    pub readme_url: Option<String>,
    /// 仓库所有者
    #[serde(rename = "repoOwner")]
    pub repo_owner: String,
    /// 仓库名称
    #[serde(rename = "repoName")]
    pub repo_name: String,
    /// 分支名称
    #[serde(rename = "repoBranch")]
    pub repo_branch: String,
}

/// 技能对象（兼容旧 API，内部使用 DiscoverableSkill）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    /// 唯一标识: "owner/name:directory" 或 "local:directory"
    pub key: String,
    /// 显示名称 (从 SKILL.md 解析)
    pub name: String,
    /// 技能描述
    pub description: String,
    /// 目录名称 (安装路径的最后一段)
    pub directory: String,
    /// GitHub README URL
    #[serde(rename = "readmeUrl")]
    pub readme_url: Option<String>,
    /// 是否已安装
    pub installed: bool,
    /// 仓库所有者
    #[serde(rename = "repoOwner")]
    pub repo_owner: Option<String>,
    /// 仓库名称
    #[serde(rename = "repoName")]
    pub repo_name: Option<String>,
    /// 分支名称
    #[serde(rename = "repoBranch")]
    pub repo_branch: Option<String>,
}

/// 仓库配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRepo {
    /// GitHub 用户/组织名
    pub owner: String,
    /// 仓库名称
    pub name: String,
    /// 分支 (默认 "main")
    pub branch: String,
    /// 是否启用
    pub enabled: bool,
}

impl SkillRepo {
    /// 校验 owner/name/branch，防止通过分支名拼出任意 GitHub URL（见 CCS-010）。
    pub fn validate(&self) -> std::result::Result<(), crate::error::AppError> {
        skill_archive::validate_repo_segment("owner", &self.owner)
            .and_then(|_| skill_archive::validate_repo_segment("name", &self.name))
            .and_then(|_| skill_archive::validate_branch_name(&self.branch))
            .map_err(crate::error::AppError::InvalidInput)
    }
}

/// 技能安装状态（旧版兼容）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillState {
    /// 是否已安装
    pub installed: bool,
    /// 安装时间
    #[serde(rename = "installedAt")]
    pub installed_at: DateTime<Utc>,
}

/// 持久化存储结构（仓库配置）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillStore {
    /// directory -> 安装状态（旧版兼容，新版不使用）
    pub skills: HashMap<String, SkillState>,
    /// 仓库列表
    pub repos: Vec<SkillRepo>,
}

impl Default for SkillStore {
    fn default() -> Self {
        SkillStore {
            skills: HashMap::new(),
            repos: vec![
                SkillRepo {
                    owner: "anthropics".to_string(),
                    name: "skills".to_string(),
                    branch: "main".to_string(),
                    enabled: true,
                },
                SkillRepo {
                    owner: "ComposioHQ".to_string(),
                    name: "awesome-claude-skills".to_string(),
                    branch: "master".to_string(),
                    enabled: true,
                },
                SkillRepo {
                    owner: "cexll".to_string(),
                    name: "myclaude".to_string(),
                    branch: "master".to_string(),
                    enabled: true,
                },
                SkillRepo {
                    owner: "JimLiu".to_string(),
                    name: "baoyu-skills".to_string(),
                    branch: "main".to_string(),
                    enabled: true,
                },
            ],
        }
    }
}

/// Skill 卸载结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillUninstallResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
}

/// Skill 更新检测结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateInfo {
    /// Skill ID
    pub id: String,
    /// Skill 名称
    pub name: String,
    /// 当前本地哈希
    pub current_hash: Option<String>,
    /// 远程最新哈希
    pub remote_hash: String,
}

/// 无法完成更新检测的 Skill（下载失败、超时或哈希计算失败）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateCheckFailure {
    /// Skill ID
    pub skill_id: String,
    /// Skill 名称
    pub name: String,
    /// 来源仓库（owner/name）
    pub repo: String,
    /// 失败原因
    pub error: String,
}

/// Skill 更新检测汇总结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillUpdateCheckResult {
    /// 有可用更新的 Skill
    pub updates: Vec<SkillUpdateInfo>,
    /// 无法检测的 Skill
    pub failed: Vec<SkillUpdateCheckFailure>,
}

/// 将仓库级别的失败展开为组内每个 Skill 的失败记录
fn repo_check_failures(
    owner: &str,
    name: &str,
    skills: &[InstalledSkill],
    error: &str,
) -> Vec<SkillUpdateCheckFailure> {
    skills
        .iter()
        .map(|skill| SkillUpdateCheckFailure {
            skill_id: skill.id.clone(),
            name: skill.name.clone(),
            repo: format!("{owner}/{name}"),
            error: error.to_string(),
        })
        .collect()
}

/// Where skill repositories are downloaded from.
fn github_base() -> url::Url {
    url::Url::parse("https://github.com/").expect("static url")
}

/// Settings key of the in-flight storage migration marker (CCS-141).
pub(crate) const STORAGE_MIGRATION_MARKER_KEY: &str = "skill_storage_migration_marker";

/// Persisted before a storage migration moves anything into the new root.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StorageMigrationMarker {
    from: SkillStorageLocation,
    to: SkillStorageLocation,
    /// Directories this migration created under the new root.
    created: Vec<String>,
    /// Every directory whose old copy is deleted once the switch is done.
    moved: Vec<String>,
}

/// Skill 存储位置迁移结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResult {
    pub migrated_count: usize,
    pub skipped_count: usize,
    pub errors: Vec<String>,
}

// ========== skills.sh API 类型 ==========

/// skills.sh API 原始响应
///
/// 注意：API 命名不一致（searchType 是 camelCase，duration_ms 是 snake_case），
/// 因此不能用 rename_all，需要逐字段指定。
#[derive(Debug, Clone, Deserialize)]
struct SkillsShApiResponse {
    pub query: String,
    #[serde(rename = "searchType")]
    #[allow(dead_code)]
    pub search_type: String,
    pub skills: Vec<SkillsShApiSkill>,
    pub count: usize,
    #[allow(dead_code)]
    pub duration_ms: u64,
}

/// skills.sh API 原始技能条目
#[derive(Debug, Clone, Deserialize)]
struct SkillsShApiSkill {
    pub id: String,
    #[serde(rename = "skillId")]
    pub skill_id: String,
    pub name: String,
    pub installs: u64,
    pub source: String,
}

/// skills.sh 搜索结果（返回给前端）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsShSearchResult {
    pub skills: Vec<SkillsShDiscoverableSkill>,
    pub total_count: usize,
    pub query: String,
}

/// skills.sh 可安装技能（返回给前端）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsShDiscoverableSkill {
    pub key: String,
    pub name: String,
    pub directory: String,
    pub repo_owner: String,
    pub repo_name: String,
    pub repo_branch: String,
    pub installs: u64,
    pub readme_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillBackupEntry {
    pub backup_id: String,
    pub backup_path: String,
    pub created_at: i64,
    pub skill: InstalledSkill,
}

/// Why a skill backup was made (CCS-257).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SkillBackupKind {
    /// The only copy of a skill that was removed: an uninstall, or an
    /// unmanaged directory an install or a cloud download (CCS-207) replaced.
    /// Listed for restore. Backups written before kinds existed are read as
    /// this kind.
    #[default]
    Uninstall,
    /// The previous version of a skill an update replaced. The skill is still
    /// installed, so these are not listed for restore.
    Update,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillBackupMetadata {
    skill: InstalledSkill,
    backup_created_at: i64,
    source_path: String,
    #[serde(default)]
    kind: SkillBackupKind,
}

/// Backups kept per [`SkillBackupKind`], so updates cannot push out the
/// backups of uninstalled skills.
pub(crate) const SKILL_BACKUP_RETAIN_COUNT: usize = 20;

/// Result of [`SkillService::update_skills`] (CCS-257).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillBatchUpdateResult {
    pub updated: Vec<InstalledSkill>,
    pub failed: Vec<SkillUpdateCheckFailure>,
}

/// Drop 时删除目录（尽力而为）
struct RemoveDirOnDrop(PathBuf);

impl Drop for RemoveDirOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// 仓库下载 / 本地 ZIP 解压所用临时目录的前缀（便于测试统计残留）
const SKILL_DOWNLOAD_TEMP_PREFIX: &str = "cc-switch-skill-";

/// 技能元数据 (从 SKILL.md 解析)
#[derive(Debug, Clone, Deserialize)]
pub struct SkillMetadata {
    pub name: Option<String>,
    pub description: Option<String>,
}

/// 导入已有 Skill 时，前端显式提交的启用应用选择
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSkillSelection {
    pub directory: String,
    #[serde(default)]
    pub apps: SkillApps,
}

#[derive(Debug, Clone, Deserialize)]
struct LegacySkillMigrationRow {
    directory: String,
    app_type: String,
}

// ========== ~/.agents/ lock 文件解析 ==========

/// `~/.agents/.skill-lock.json` 文件结构
#[derive(Deserialize)]
struct AgentsLockFile {
    skills: HashMap<String, AgentsLockSkill>,
}

/// lock 文件中单个 skill 的信息
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentsLockSkill {
    source: Option<String>,
    source_type: Option<String>,
    source_url: Option<String>,
    skill_path: Option<String>,
    branch: Option<String>,
    source_branch: Option<String>,
}

#[derive(Debug, Clone)]
struct LockRepoInfo {
    owner: String,
    repo: String,
    skill_path: Option<String>,
    branch: Option<String>,
}

fn normalize_optional_branch(branch: Option<String>) -> Option<String> {
    branch.and_then(|b| {
        let trimmed = b.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn parse_branch_from_source_url(source_url: Option<&str>) -> Option<String> {
    let source_url = source_url?;
    let source_url = source_url.trim();
    if source_url.is_empty() {
        return None;
    }

    // 支持 https://github.com/owner/repo/tree/<branch>/...
    if let Some((_, after_tree)) = source_url.split_once("/tree/") {
        let branch = after_tree
            .split('/')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        return Some(branch.to_string());
    }

    // 支持 URL fragment: ...git#branch
    if let Some((_, fragment)) = source_url.split_once('#') {
        let branch = fragment
            .split('&')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        return Some(branch.to_string());
    }

    // 支持 query: ...?branch=xxx / ?ref=xxx
    if let Some((_, query)) = source_url.split_once('?') {
        for pair in query.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            if matches!(key, "branch" | "ref") {
                let branch = value.trim();
                if !branch.is_empty() {
                    return Some(branch.to_string());
                }
            }
        }
    }

    None
}

/// 获取 `~/.agents/skills/` 目录（存在时返回）
fn get_agents_skills_dir() -> Option<PathBuf> {
    let dir = crate::config::get_home_dir().join(".agents").join("skills");
    dir.exists().then_some(dir)
}

/// 解析 `~/.agents/.skill-lock.json`，返回 skill_name -> 仓库信息
fn parse_agents_lock() -> HashMap<String, LockRepoInfo> {
    let path = crate::config::get_home_dir()
        .join(".agents")
        .join(".skill-lock.json");
    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                log::debug!("未找到 agents lock 文件: {}", path.display());
            } else {
                log::warn!("读取 agents lock 文件失败 ({}): {}", path.display(), e);
            }
            return HashMap::new();
        }
    };
    let lock: AgentsLockFile = match serde_json::from_str(&content) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("解析 agents lock 文件失败 ({}): {}", path.display(), e);
            return HashMap::new();
        }
    };
    let parsed: HashMap<String, LockRepoInfo> = lock
        .skills
        .into_iter()
        .filter_map(|(name, skill)| {
            let source = skill.source?;
            if skill.source_type.as_deref() != Some("github") {
                return None;
            }
            let (owner, repo) = source.split_once('/')?;
            let branch = normalize_optional_branch(skill.branch)
                .or_else(|| normalize_optional_branch(skill.source_branch))
                .or_else(|| parse_branch_from_source_url(skill.source_url.as_deref()));
            Some((
                name,
                LockRepoInfo {
                    owner: owner.to_string(),
                    repo: repo.to_string(),
                    skill_path: skill.skill_path,
                    branch,
                },
            ))
        })
        .collect();
    log::info!(
        "agents lock 文件解析完成，共识别 {} 个 github skill",
        parsed.len()
    );
    parsed
}

// ========== SkillService ==========

pub struct SkillService;

/// Process-wide lock that serializes skill mutations (CCS-230). See
/// [`SkillService::lock_mutations`].
static SKILL_MUTATION_LOCK: Mutex<()> = Mutex::new(());

/// Proof that the skill mutation lock is held; dropping it releases the lock.
#[must_use = "the skill mutation lock is released when the guard is dropped"]
pub struct SkillMutationGuard {
    _guard: MutexGuard<'static, ()>,
}

/// Test failpoint: [`SkillService::update_downloaded`] panics for this skill id.
#[cfg(test)]
static PANIC_WHILE_UPDATING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The message of a caught panic.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown panic")
}

/// 在阻塞线程上运行同步文件操作（目录复制、ZIP 解压、哈希），
/// 避免在 async 方法里直接阻塞 tokio 工作线程。
async fn run_blocking<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| anyhow!("blocking task failed: {e}"))?
}

impl Default for SkillService {
    fn default() -> Self {
        Self::new()
    }
}

impl SkillService {
    pub fn new() -> Self {
        Self
    }

    /// Take the process-wide skill mutation lock (CCS-230).
    ///
    /// Everything that changes the skills root (SSOT), the app skill
    /// directories or the installed-skill rows holds it while it does so:
    /// install and update (after their download), toggle, uninstall, restore
    /// from backup, import, ZIP install, storage migration and its startup
    /// recovery, [`Self::sync_to_app`], and the cloud-sync snapshot restore.
    /// Code outside this service that replaces the skills root or the skill
    /// rows must hold it too.
    ///
    /// Blocks until the running mutation is done: call it from a blocking
    /// thread, never across network I/O or an `.await` (the guard is not
    /// `Send`). It is not re-entrant: while holding it, do not call any of the
    /// public mutation functions listed above. A panic in a previous holder
    /// does not poison it.
    pub fn lock_mutations() -> SkillMutationGuard {
        SkillMutationGuard {
            _guard: SKILL_MUTATION_LOCK
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// 构建 Skill 文档 URL（指向仓库中的 SKILL.md 文件）
    fn build_skill_doc_url(owner: &str, repo: &str, branch: &str, doc_path: &str) -> String {
        format!("https://github.com/{owner}/{repo}/blob/{branch}/{doc_path}")
    }

    /// 从旧 readme_url 中提取仓库内文档路径，兼容 `blob`/`tree` 两种格式
    fn extract_doc_path_from_url(url: &str) -> Option<String> {
        let marker = if url.contains("/blob/") {
            "/blob/"
        } else if url.contains("/tree/") {
            "/tree/"
        } else {
            return None;
        };

        let (_, tail) = url.split_once(marker)?;
        let (_, path) = tail.split_once('/')?;
        if path.is_empty() {
            return None;
        }
        Some(path.to_string())
    }

    // ========== 路径管理 ==========

    /// 获取 SSOT 目录（根据设置返回 ~/.cc-switch/skills/ 或 ~/.agents/skills/）
    pub fn get_ssot_dir() -> Result<PathBuf> {
        let location = crate::settings::get_skill_storage_location();
        let dir = match location {
            SkillStorageLocation::CcSwitch => get_app_config_dir().join("skills"),
            SkillStorageLocation::Unified => {
                crate::config::get_home_dir().join(".agents").join("skills")
            }
        };
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// 获取 Skill 卸载备份目录（~/.cc-switch/skill-backups/）
    fn get_backup_dir() -> Result<PathBuf> {
        let dir = get_app_config_dir().join("skill-backups");
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// 获取应用的 skills 目录
    pub fn get_app_skills_dir(app: &AppType) -> Result<PathBuf> {
        // 目录覆盖：优先使用用户在 settings.json 中配置的 override 目录
        match app {
            AppType::Claude => {
                if let Some(custom) = crate::settings::get_claude_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::ClaudeDesktop => {}
            AppType::Codex => {
                if let Some(custom) = crate::settings::get_codex_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::Gemini => {
                if let Some(custom) = crate::settings::get_gemini_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::GrokBuild => {
                if let Some(custom) = crate::settings::get_grok_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::OpenCode => {
                if let Some(custom) = crate::settings::get_opencode_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::OpenClaw => {
                if let Some(custom) = crate::settings::get_openclaw_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::Hermes => {
                if let Some(custom) = crate::settings::get_hermes_override_dir() {
                    return Ok(custom.join("skills"));
                }
            }
        }

        // 默认路径：回退到用户主目录下的标准位置。
        // 必须走 get_home_dir()（可被 CC_SWITCH_TEST_HOME 覆盖）：Windows 上 dirs::home_dir()
        // 走 Known Folder API，测试无法隔离真实用户目录。
        let home = crate::config::get_home_dir();

        Ok(match app {
            AppType::Claude => home.join(".claude").join("skills"),
            AppType::ClaudeDesktop => home.join(".claude-desktop").join("skills"),
            AppType::Codex => home.join(".codex").join("skills"),
            AppType::Gemini => home.join(".gemini").join("skills"),
            AppType::GrokBuild => home.join(".grok").join("skills"),
            AppType::OpenCode => home.join(".config").join("opencode").join("skills"),
            AppType::OpenClaw => home.join(".openclaw").join("skills"),
            AppType::Hermes => crate::hermes_config::get_hermes_dir().join("skills"),
        })
    }

    // ========== 统一管理方法 ==========

    /// 获取所有已安装的 Skills
    pub fn get_all_installed(db: &Arc<Database>) -> Result<Vec<InstalledSkill>> {
        let skills = db.get_all_installed_skills()?;
        Ok(skills.into_values().collect())
    }

    /// 安装 Skill
    ///
    /// 流程：
    /// 1. 下载到 SSOT 目录
    /// 2. 保存到数据库
    /// 3. 同步到启用的应用目录
    pub async fn install(
        &self,
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
    ) -> Result<InstalledSkill> {
        // 允许多级目录（如 a/b/c），但必须是安全的相对路径。
        let source_rel = Self::sanitize_skill_source_path(&skill.directory).ok_or_else(|| {
            anyhow!(format_skill_error(
                "INVALID_SKILL_DIRECTORY",
                &[("directory", &skill.directory)],
                Some("checkZipContent"),
            ))
        })?;
        // 安装目录名始终使用最后一段，避免在 SSOT 中创建多级目录。
        let install_name = source_rel
            .file_name()
            .and_then(|name| Self::sanitize_install_name(&name.to_string_lossy()))
            .ok_or_else(|| {
                anyhow!(format_skill_error(
                    "INVALID_SKILL_DIRECTORY",
                    &[("directory", &skill.directory)],
                    Some("checkZipContent"),
                ))
            })?;

        // 已安装同名 directory：同一仓库只更新启用状态，其他仓库报冲突（无需下载）
        let existing = {
            let db = db.clone();
            let skill = skill.clone();
            let install_name = install_name.clone();
            let current_app = current_app.clone();
            run_blocking(move || {
                let _lock = Self::lock_mutations();
                Self::enable_existing_install(&db, &skill, &install_name, &current_app)
            })
            .await?
        };
        if let Some(existing) = existing {
            return Ok(existing);
        }

        // 始终下载：SSOT 中已存在的同名目录可能来自其他来源，不能未经校验直接认领
        let (temp_dir, repo_branch) = {
            let repo = SkillRepo {
                owner: skill.repo_owner.clone(),
                name: skill.repo_name.clone(),
                branch: skill.repo_branch.clone(),
                enabled: true,
            };

            // 下载仓库
            timeout(
                std::time::Duration::from_secs(60),
                self.download_repo(&repo),
            )
            .await
            .map_err(|_| {
                anyhow!(format_skill_error(
                    "DOWNLOAD_TIMEOUT",
                    &[
                        ("owner", &repo.owner),
                        ("name", &repo.name),
                        ("timeout", "60")
                    ],
                    Some("checkNetwork"),
                ))
            })??
        };

        // 复制、哈希、写入应用目录均为同步文件操作：放到阻塞线程上
        let db = db.clone();
        let skill = skill.clone();
        let current_app = current_app.clone();
        run_blocking(move || {
            Self::install_downloaded(
                &db,
                &skill,
                &current_app,
                temp_dir,
                repo_branch,
                &source_rel,
                &install_name,
            )
        })
        .await
    }

    /// The part of [`Self::install`] after the download, under the skill
    /// mutation lock (CCS-230). The download ran without the lock, so the
    /// installed rows and the storage root are looked at again here: another
    /// install of the same directory may have finished, or the storage may
    /// have moved, in the meantime.
    fn install_downloaded(
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
        temp_dir: PathBuf,
        repo_branch: String,
        source_rel: &Path,
        install_name: &str,
    ) -> Result<InstalledSkill> {
        // Removes the download on every path, including the early returns.
        let _temp_cleanup = RemoveDirOnDrop(temp_dir.clone());
        let _lock = Self::lock_mutations();
        if let Some(existing) = Self::enable_existing_install(db, skill, install_name, current_app)?
        {
            return Ok(existing);
        }
        let dest = Self::get_ssot_dir()?.join(install_name);
        Self::finish_install(
            db,
            skill,
            current_app,
            temp_dir,
            repo_branch,
            source_rel,
            install_name,
            &dest,
        )
    }

    /// Handle an install whose directory name is already taken by an
    /// installed skill. Same repository: enable it for `current_app` and
    /// return the updated row. Another repository: `SKILL_DIRECTORY_CONFLICT`.
    /// `Ok(None)` when the name is free. The caller holds the skill mutation
    /// lock, so the row read here is current.
    fn enable_existing_install(
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        install_name: &str,
        current_app: &AppType,
    ) -> Result<Option<InstalledSkill>> {
        let existing_skills = db.get_all_installed_skills()?;
        let Some(existing) = existing_skills
            .values()
            .find(|existing| existing.directory.eq_ignore_ascii_case(install_name))
        else {
            return Ok(None);
        };

        let same_repo = existing.repo_owner.as_deref() == Some(&skill.repo_owner)
            && existing.repo_name.as_deref() == Some(&skill.repo_name);
        if !same_repo {
            return Err(anyhow!(format_skill_error(
                "SKILL_DIRECTORY_CONFLICT",
                &[
                    ("directory", install_name),
                    (
                        "existing_repo",
                        &format!(
                            "{}/{}",
                            existing.repo_owner.as_deref().unwrap_or("unknown"),
                            existing.repo_name.as_deref().unwrap_or("unknown")
                        )
                    ),
                    (
                        "new_repo",
                        &format!("{}/{}", skill.repo_owner, skill.repo_name)
                    ),
                ],
                Some("uninstallFirst"),
            )));
        }

        // 同一仓库的同名 skill，返回现有记录（更新启用状态）
        let mut updated = existing.clone();
        updated.apps.set_enabled_for(current_app, true);
        db.save_skill(&updated)?;
        Self::sync_to_app_dir(&updated.directory, current_app)?;
        log::info!(
            "Skill {} 已存在，更新 {:?} 启用状态",
            updated.name,
            current_app
        );
        Ok(Some(updated))
    }

    /// 安装的同步部分：从解压的仓库复制到 SSOT、计算哈希、写数据库并同步到应用目录。
    #[allow(clippy::too_many_arguments)]
    fn finish_install(
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
        temp_dir: PathBuf,
        repo_branch: String,
        source_rel: &Path,
        install_name: &str,
        dest: &Path,
    ) -> Result<InstalledSkill> {
        // Removes the download on every path, including early returns.
        let _temp_cleanup = RemoveDirOnDrop(temp_dir.clone());

        let source =
            Self::resolve_skill_source_dir(&temp_dir, &skill.directory).ok_or_else(|| {
                let missing = temp_dir.join(source_rel).display().to_string();
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &missing)],
                    Some("checkRepoUrl"),
                ))
            })?;

        let canonical_temp = temp_dir.canonicalize().unwrap_or_else(|_| temp_dir.clone());
        let canonical_source = source.canonicalize().map_err(|_| {
            anyhow!(format_skill_error(
                "SKILL_DIR_NOT_FOUND",
                &[("path", &source.display().to_string())],
                Some("checkRepoUrl"),
            ))
        })?;
        if !canonical_source.starts_with(&canonical_temp) || !canonical_source.is_dir() {
            return Err(anyhow!(format_skill_error(
                "INVALID_SKILL_DIRECTORY",
                &[("directory", &skill.directory)],
                Some("checkZipContent"),
            )));
        }

        // 复制到 SSOT
        Self::materialize_into_ssot(&canonical_source, dest, install_name, || {
            Self::record_installed(db, skill, current_app, repo_branch, install_name, dest)
        })
    }

    /// Write the database row for a freshly placed install and link it into the
    /// current app. Runs inside [`Self::materialize_into_ssot`], so a failure
    /// here also takes the new SSOT directory out again.
    fn record_installed(
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
        repo_branch: String,
        install_name: &str,
        dest: &Path,
    ) -> Result<InstalledSkill> {
        // 使用实际下载成功的分支，避免 readme_url / repo_branch 与真实分支不一致。
        if repo_branch != skill.repo_branch {
            log::info!(
                "Skill {}/{} 分支自动回退: {} -> {}",
                skill.repo_owner,
                skill.repo_name,
                skill.repo_branch,
                repo_branch
            );
        }

        let doc_path = skill
            .readme_url
            .as_deref()
            .and_then(Self::extract_doc_path_from_url)
            .map(|path| {
                if path.ends_with("/SKILL.md") || path == "SKILL.md" {
                    path
                } else {
                    format!("{}/SKILL.md", path.trim_end_matches('/'))
                }
            })
            .unwrap_or_else(|| format!("{}/SKILL.md", skill.directory.trim_end_matches('/')));

        let readme_url = Some(Self::build_skill_doc_url(
            &skill.repo_owner,
            &skill.repo_name,
            &repo_branch,
            &doc_path,
        ));

        // 创建 InstalledSkill 记录
        // 计算内容哈希
        let content_hash = Self::compute_dir_hash(dest).map(Some).unwrap_or_else(|e| {
            log::warn!("Failed to compute content hash for {}: {e}", install_name);
            None
        });

        let installed_skill = InstalledSkill {
            id: skill.key.clone(),
            name: skill.name.clone(),
            description: if skill.description.is_empty() {
                None
            } else {
                Some(skill.description.clone())
            },
            directory: install_name.to_string(),
            repo_owner: Some(skill.repo_owner.clone()),
            repo_name: Some(skill.repo_name.clone()),
            repo_branch: Some(repo_branch),
            readme_url,
            apps: SkillApps::only(current_app),
            installed_at: chrono::Utc::now().timestamp(),
            content_hash,
            updated_at: 0,
        };

        // 保存到数据库
        db.save_skill(&installed_skill)?;

        // 同步到当前应用目录
        if let Err(err) = Self::sync_to_app_dir(install_name, current_app) {
            let _ = db.delete_skill(&installed_skill.id);
            return Err(err);
        }

        log::info!(
            "Skill {} 安装成功，已启用 {:?}",
            installed_skill.name,
            current_app
        );

        Ok(installed_skill)
    }

    /// 卸载 Skill
    ///
    /// 流程：
    /// 1. 从所有应用目录删除
    /// 2. 从 SSOT 删除
    /// 3. 从数据库删除
    pub fn uninstall(db: &Arc<Database>, id: &str) -> Result<SkillUninstallResult> {
        let _lock = Self::lock_mutations();
        // 获取 skill 信息
        let skill = db
            .get_installed_skill(id)?
            .ok_or_else(|| anyhow!("Skill not found: {id}"))?;

        let backup_path = Self::create_installed_skill_backup(&skill, SkillBackupKind::Uninstall)?
            .map(|path| path.to_string_lossy().to_string());

        // 从所有应用目录删除
        for app in AppType::all() {
            let _ = Self::remove_from_app(&skill.directory, &app);
        }

        // 从 SSOT 删除
        let ssot_dir = Self::get_ssot_dir()?;
        let skill_path = ssot_dir.join(&skill.directory);
        if skill_path.exists() {
            fs::remove_dir_all(&skill_path)?;
        }

        // 从数据库删除
        db.delete_skill(id)?;

        log::info!(
            "Skill {} 卸载成功{}",
            skill.name,
            backup_path
                .as_deref()
                .map(|path| format!(", backup: {path}"))
                .unwrap_or_default()
        );

        Ok(SkillUninstallResult { backup_path })
    }

    // ========== 更新检测 ==========

    /// 计算目录内容的 SHA-256 哈希
    ///
    /// 递归遍历目录下所有非隐藏文件，按相对路径字典序排列，
    /// 将 "相对路径\0内容\0" 逐文件 feed 给同一个 hasher。
    pub fn compute_dir_hash(dir: &Path) -> Result<String> {
        use sha2::{Digest, Sha256};

        let mut files: Vec<PathBuf> = Vec::new();
        Self::collect_files_for_hash(dir, dir, &mut files)?;
        files.sort();

        let mut hasher = Sha256::new();
        for file_path in &files {
            let relative = file_path.strip_prefix(dir).unwrap_or(file_path);
            let rel_str = relative.to_string_lossy().replace('\\', "/");
            hasher.update(rel_str.as_bytes());
            hasher.update(b"\0");
            let content = fs::read(file_path)
                .with_context(|| format!("读取文件失败: {}", file_path.display()))?;
            hasher.update(&content);
            hasher.update(b"\0");
        }

        Ok(format!("{:x}", hasher.finalize()))
    }

    /// 递归收集目录下所有非隐藏文件
    #[allow(clippy::only_used_in_recursion)]
    fn collect_files_for_hash(base: &Path, current: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
        let entries = fs::read_dir(current)
            .with_context(|| format!("读取目录失败: {}", current.display()))?;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                Self::collect_files_for_hash(base, &path, files)?;
            } else {
                files.push(path);
            }
        }
        Ok(())
    }

    /// 检查所有已安装 Skill 的更新
    ///
    /// 仅检查有 repo_owner 的 Skill（本地 Skill 跳过），
    /// 按仓库分组下载，避免重复下载同一仓库。
    /// 无法下载的仓库及哈希计算失败的 Skill 记录在 `failed` 中，
    /// 而不是被静默跳过。
    pub async fn check_updates(&self, db: &Arc<Database>) -> Result<SkillUpdateCheckResult> {
        let skills = db.get_all_installed_skills()?;
        let mut updates = Vec::new();
        let mut failed = Vec::new();

        // 按 (owner, name, branch) 分组
        let mut repo_groups: HashMap<(String, String, String), Vec<InstalledSkill>> =
            HashMap::new();

        for skill in skills.into_values() {
            let (owner, name, branch) =
                match (&skill.repo_owner, &skill.repo_name, &skill.repo_branch) {
                    (Some(o), Some(n), Some(b)) => (o.clone(), n.clone(), b.clone()),
                    (Some(o), Some(n), None) => (o.clone(), n.clone(), "main".to_string()),
                    _ => continue,
                };
            repo_groups
                .entry((owner, name, branch))
                .or_default()
                .push(skill);
        }

        let ssot_dir = Self::get_ssot_dir()?;

        for ((owner, name, branch), group_skills) in &repo_groups {
            let repo = SkillRepo {
                owner: owner.clone(),
                name: name.clone(),
                branch: branch.clone(),
                enabled: true,
            };

            // 下载仓库 ZIP
            let (temp_dir, _used_branch) = match timeout(
                std::time::Duration::from_secs(60),
                self.download_repo(&repo),
            )
            .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(e)) => {
                    log::warn!("检查更新时下载 {}/{} 失败: {e}", owner, name);
                    failed.extend(repo_check_failures(
                        owner,
                        name,
                        group_skills,
                        &e.to_string(),
                    ));
                    continue;
                }
                Err(_) => {
                    log::warn!("检查更新时下载 {}/{} 超时", owner, name);
                    failed.extend(repo_check_failures(
                        owner,
                        name,
                        group_skills,
                        "download timed out after 60s",
                    ));
                    continue;
                }
            };

            // 扫描与哈希计算为同步文件操作：放到阻塞线程上
            let db = db.clone();
            let ssot_dir = ssot_dir.clone();
            let owner = owner.clone();
            let name = name.clone();
            let group_skills = group_skills.clone();
            let (group_updates, group_failed) = run_blocking(move || {
                let mut updates = Vec::new();
                let mut failed = Vec::new();
                // 扫描仓库中的所有 Skill 目录
                let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
                let _ = SkillService.scan_dir_recursive(
                    &temp_dir,
                    &temp_dir,
                    &repo,
                    &mut remote_skills,
                );

                for skill in &group_skills {
                    // 在远程仓库中找到匹配的 Skill 目录
                    let remote_match = remote_skills.iter().find(|rs| {
                        // 匹配方式：安装名称的最后一段
                        let remote_install_name =
                            rs.directory.rsplit('/').next().unwrap_or(&rs.directory);
                        remote_install_name.eq_ignore_ascii_case(&skill.directory)
                    });

                    let remote_skill_dir = match remote_match {
                        Some(rs) => {
                            match Self::resolve_skill_source_dir(&temp_dir, &rs.directory) {
                                Some(path) => path,
                                None => continue,
                            }
                        }
                        None => continue,
                    };

                    let remote_hash = match Self::compute_dir_hash(&remote_skill_dir) {
                        Ok(h) => h,
                        Err(e) => {
                            log::warn!("计算远程哈希失败 {}: {e}", skill.id);
                            failed.extend(repo_check_failures(
                                &owner,
                                &name,
                                std::slice::from_ref(skill),
                                &e.to_string(),
                            ));
                            continue;
                        }
                    };

                    // 本地哈希：优先数据库，否则实时计算
                    let local_hash = match &skill.content_hash {
                        Some(h) => Some(h.clone()),
                        None => {
                            let local_dir = ssot_dir.join(&skill.directory);
                            if local_dir.exists() {
                                match Self::compute_dir_hash(&local_dir) {
                                    Ok(h) => {
                                        let _ = db.update_skill_hash(&skill.id, &h, 0);
                                        Some(h)
                                    }
                                    Err(_) => None,
                                }
                            } else {
                                None
                            }
                        }
                    };

                    if local_hash.as_deref() != Some(&remote_hash) {
                        updates.push(SkillUpdateInfo {
                            id: skill.id.clone(),
                            name: skill.name.clone(),
                            current_hash: local_hash,
                            remote_hash,
                        });
                    }
                }

                let _ = fs::remove_dir_all(&temp_dir);
                Ok((updates, failed))
            })
            .await?;
            updates.extend(group_updates);
            failed.extend(group_failed);
        }

        Ok(SkillUpdateCheckResult { updates, failed })
    }

    /// The repository (and branch) a skill is updated from; `None` for a local skill.
    fn update_source(skill: &InstalledSkill) -> Option<SkillRepo> {
        Some(SkillRepo {
            owner: skill.repo_owner.clone()?,
            name: skill.repo_name.clone()?,
            branch: skill
                .repo_branch
                .clone()
                .unwrap_or_else(|| "main".to_string()),
            enabled: true,
        })
    }

    /// Download `repo` for an update, giving up after 60 seconds.
    async fn download_for_update(
        &self,
        base: &url::Url,
        repo: &SkillRepo,
    ) -> Result<(PathBuf, String)> {
        timeout(
            std::time::Duration::from_secs(60),
            self.download_repo_from(base, repo),
        )
        .await
        .map_err(|_| {
            anyhow!(format_skill_error(
                "DOWNLOAD_TIMEOUT",
                &[
                    ("owner", &repo.owner),
                    ("name", &repo.name),
                    ("timeout", "60")
                ],
                Some("checkNetwork"),
            ))
        })?
    }

    /// 更新单个 Skill（重新下载并替换本地文件）
    pub async fn update_skill(&self, db: &Arc<Database>, skill_id: &str) -> Result<InstalledSkill> {
        let skill = db
            .get_installed_skill(skill_id)?
            .ok_or_else(|| anyhow!("Skill not found: {skill_id}"))?;
        let repo = Self::update_source(&skill)
            .ok_or_else(|| anyhow!("Cannot update local skill: {skill_id}"))?;

        // 下载仓库
        let (temp_dir, used_branch) = self.download_for_update(&github_base(), &repo).await?;

        // 扫描、复制、哈希、写应用目录均为同步文件操作：放到阻塞线程上
        let db = db.clone();
        run_blocking(move || {
            let _temp_cleanup = RemoveDirOnDrop(temp_dir.clone());
            Self::update_downloaded(&db, &skill, &temp_dir, &repo, used_branch)
        })
        .await
    }

    /// Update several skills, downloading each repository and branch once
    /// (CCS-257). A skill that cannot be updated is reported in `failed`; the
    /// others are still updated.
    pub async fn update_skills(
        &self,
        db: &Arc<Database>,
        skill_ids: &[String],
    ) -> Result<SkillBatchUpdateResult> {
        self.update_skills_from(&github_base(), db, skill_ids).await
    }

    async fn update_skills_from(
        &self,
        base: &url::Url,
        db: &Arc<Database>,
        skill_ids: &[String],
    ) -> Result<SkillBatchUpdateResult> {
        let mut result = SkillBatchUpdateResult::default();
        let fail =
            |skill_id: &str, name: &str, repo: &str, error: String| SkillUpdateCheckFailure {
                skill_id: skill_id.to_string(),
                name: name.to_string(),
                repo: repo.to_string(),
                error,
            };

        let mut groups: Vec<(SkillRepo, Vec<InstalledSkill>)> = Vec::new();
        for skill_id in skill_ids {
            let Some(skill) = db.get_installed_skill(skill_id)? else {
                let error = format!("Skill not found: {skill_id}");
                result.failed.push(fail(skill_id, skill_id, "", error));
                continue;
            };
            let Some(repo) = Self::update_source(&skill) else {
                let error = format!("Cannot update local skill: {skill_id}");
                result.failed.push(fail(skill_id, &skill.name, "", error));
                continue;
            };
            let same_source = |(group, _): &&mut (SkillRepo, Vec<InstalledSkill>)| {
                group.owner == repo.owner && group.name == repo.name && group.branch == repo.branch
            };
            match groups.iter_mut().find(same_source) {
                Some((_, skills)) => skills.push(skill),
                None => groups.push((repo, vec![skill])),
            }
        }

        for (repo, skills) in groups {
            let repo_label = format!("{}/{}", repo.owner, repo.name);
            let (temp_dir, used_branch) = match self.download_for_update(base, &repo).await {
                Ok(download) => download,
                Err(e) => {
                    result.failed.extend(repo_check_failures(
                        &repo.owner,
                        &repo.name,
                        &skills,
                        &e.to_string(),
                    ));
                    continue;
                }
            };

            // If the blocking task itself fails (cancelled at shutdown), this
            // group's skills fail and the other groups still go ahead.
            let group: Vec<(String, String)> = skills
                .iter()
                .map(|skill| (skill.id.clone(), skill.name.clone()))
                .collect();
            let db = db.clone();
            let outcomes = match run_blocking(move || {
                let _temp_cleanup = RemoveDirOnDrop(temp_dir.clone());
                Ok(skills
                    .into_iter()
                    .map(|skill| {
                        // Each skill is saved as it is applied, so a panic on
                        // one fails that skill only: the ones before it stay
                        // reported as updated.
                        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
                            Self::update_downloaded(
                                &db,
                                &skill,
                                &temp_dir,
                                &repo,
                                used_branch.clone(),
                            )
                        }))
                        .unwrap_or_else(|panic| {
                            Err(anyhow!(
                                "skill update panicked: {}",
                                panic_message(panic.as_ref())
                            ))
                        });
                        (skill, outcome)
                    })
                    .collect::<Vec<_>>())
            })
            .await
            {
                Ok(outcomes) => outcomes,
                Err(e) => {
                    log::error!("Updating the skills of {repo_label} failed: {e}");
                    let error = e.to_string();
                    for (id, name) in &group {
                        result
                            .failed
                            .push(fail(id, name, &repo_label, error.clone()));
                    }
                    continue;
                }
            };
            for (skill, outcome) in outcomes {
                match outcome {
                    Ok(updated) => result.updated.push(updated),
                    Err(e) => {
                        result
                            .failed
                            .push(fail(&skill.id, &skill.name, &repo_label, e.to_string()))
                    }
                }
            }
        }

        Ok(result)
    }

    /// The part of [`Self::update_skill`] after the download. `read_before`
    /// is the row as it was when the download started; only its id and
    /// directory are used. The row itself is read again under the skill
    /// mutation lock (CCS-230), so an app toggled during the download stays
    /// toggled and a skill uninstalled meanwhile is not brought back.
    fn update_downloaded(
        db: &Arc<Database>,
        read_before: &InstalledSkill,
        temp_dir: &Path,
        repo: &SkillRepo,
        used_branch: String,
    ) -> Result<InstalledSkill> {
        #[cfg(test)]
        {
            let fail_here = PANIC_WHILE_UPDATING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_deref()
                == Some(read_before.id.as_str());
            if fail_here {
                panic!("test failpoint: updating {} panicked", read_before.id);
            }
        }
        // 在解压的仓库中查找 Skill 源目录
        let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
        let _ = SkillService.scan_dir_recursive(temp_dir, temp_dir, repo, &mut remote_skills);

        let remote_match = remote_skills
            .iter()
            .find(|rs| {
                let remote_install_name = rs.directory.rsplit('/').next().unwrap_or(&rs.directory);
                remote_install_name.eq_ignore_ascii_case(&read_before.directory)
            })
            .ok_or_else(|| {
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &read_before.directory)],
                    Some("checkRepoUrl"),
                ))
            })?;

        let source =
            Self::resolve_skill_source_dir(temp_dir, &remote_match.directory).ok_or_else(|| {
                let missing = temp_dir.join(&remote_match.directory).display().to_string();
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &missing)],
                    Some("checkRepoUrl"),
                ))
            })?;

        let _lock = Self::lock_mutations();
        let skill = db
            .get_installed_skill(&read_before.id)?
            .ok_or_else(|| anyhow!("Skill not found: {}", read_before.id))?;
        let ssot_dir = Self::get_ssot_dir()?;
        Self::apply_update(
            db,
            &ssot_dir,
            &skill,
            &source,
            &repo.owner,
            &repo.name,
            used_branch,
        )
    }

    /// Replace an installed skill's SSOT content with `source` (CCS-147).
    ///
    /// The new content is staged first; the backup must succeed before anything
    /// is replaced; the swap is undone if the database write fails. A failure
    /// at any step leaves the previous SSOT directory and row unchanged.
    /// The caller holds the skill mutation lock and passes the stored row.
    fn apply_update(
        db: &Arc<Database>,
        ssot_dir: &Path,
        skill: &InstalledSkill,
        source: &Path,
        owner: &str,
        name: &str,
        used_branch: String,
    ) -> Result<InstalledSkill> {
        let staged = ssot::stage(source, ssot_dir, &skill.directory)?;

        Self::create_installed_skill_backup(skill, SkillBackupKind::Update).with_context(|| {
            format!(
                "failed to back up skill {} before updating it; nothing was changed",
                skill.directory
            )
        })?;

        let new_hash = Self::compute_dir_hash(staged.path()).ok();
        let (new_name, new_description) =
            Self::read_skill_name_desc(&staged.path().join("SKILL.md"), &skill.directory);

        let doc_path = skill
            .readme_url
            .as_deref()
            .and_then(Self::extract_doc_path_from_url)
            .unwrap_or_else(|| format!("{}/SKILL.md", skill.directory.trim_end_matches('/')));
        let readme_url = Some(Self::build_skill_doc_url(
            owner,
            name,
            &used_branch,
            &doc_path,
        ));

        let updated_skill = InstalledSkill {
            id: skill.id.clone(),
            name: new_name,
            description: new_description,
            directory: skill.directory.clone(),
            repo_owner: skill.repo_owner.clone(),
            repo_name: skill.repo_name.clone(),
            repo_branch: Some(used_branch),
            readme_url,
            apps: skill.apps.clone(),
            installed_at: skill.installed_at,
            content_hash: new_hash,
            updated_at: chrono::Utc::now().timestamp(),
        };

        let dest = ssot_dir.join(&skill.directory);
        ssot::commit(staged, &dest, || Ok(db.save_skill(&updated_skill)?))?;

        // 同步到所有已启用的应用目录
        for app in updated_skill.apps.enabled_apps() {
            if let Err(e) = Self::sync_to_app_dir(&updated_skill.directory, &app) {
                log::warn!("同步更新后的 skill 到 {:?} 失败: {e}", app);
            }
        }

        log::info!("Skill {} 更新成功", updated_skill.name);
        Ok(updated_skill)
    }

    /// 为缺少 content_hash 的已安装 Skill 补算哈希
    pub fn backfill_content_hashes(db: &Arc<Database>) -> Result<usize> {
        let skills = db.get_all_installed_skills()?;
        let ssot_dir = Self::get_ssot_dir()?;
        let mut count = 0;

        for skill in skills.values() {
            if skill.content_hash.is_some() {
                continue;
            }
            let skill_dir = ssot_dir.join(&skill.directory);
            if !skill_dir.exists() {
                continue;
            }
            match Self::compute_dir_hash(&skill_dir) {
                Ok(hash) => {
                    let _ = db.update_skill_hash(&skill.id, &hash, 0);
                    count += 1;
                }
                Err(e) => {
                    log::warn!("补算哈希失败 {}: {e}", skill.id);
                }
            }
        }

        if count > 0 {
            log::info!("已为 {count} 个 Skill 补算内容哈希");
        }
        Ok(count)
    }

    /// Whether two paths resolve to the same directory on disk.
    fn same_dir(a: &Path, b: &Path) -> bool {
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    fn ssot_dir_for(location: SkillStorageLocation) -> PathBuf {
        match location {
            SkillStorageLocation::CcSwitch => get_app_config_dir().join("skills"),
            SkillStorageLocation::Unified => {
                crate::config::get_home_dir().join(".agents").join("skills")
            }
        }
    }

    fn write_migration_marker(db: &Database, marker: &StorageMigrationMarker) -> Result<()> {
        db.set_setting(
            STORAGE_MIGRATION_MARKER_KEY,
            &serde_json::to_string(marker)?,
        )?;
        Ok(())
    }

    /// 迁移 Skill 存储位置（在两个 SSOT 目录间移动文件）
    ///
    /// Two-phase (CCS-141):
    /// 1. Stage a copy of every skill under the new root and verify SKILL.md and
    ///    its hash. Any failure or conflicting destination aborts: staged copies
    ///    are removed and the setting stays unchanged.
    /// 2. Write a marker, move the staged copies into place, switch the setting.
    /// 3. Relink every app, then delete the old copies and clear the marker.
    ///
    /// [`Self::recover_interrupted_storage_migration`] finishes or rolls back a
    /// run that crashed between these steps.
    pub fn migrate_storage(
        db: &Arc<Database>,
        target: SkillStorageLocation,
    ) -> Result<MigrationResult> {
        let _lock = Self::lock_mutations();
        let current = crate::settings::get_skill_storage_location();
        if current == target {
            return Ok(MigrationResult {
                migrated_count: 0,
                skipped_count: 0,
                errors: vec![],
            });
        }

        let old_dir = Self::get_ssot_dir()?;
        let new_dir = Self::ssot_dir_for(target);
        fs::create_dir_all(&new_dir)?;

        // Both locations can resolve to one directory (a symlinked or
        // overridden root). Nothing to move then: just switch the setting.
        // Treating it as a move would "adopt" each skill and then delete the
        // only copy as the old one.
        if Self::same_dir(&old_dir, &new_dir) {
            crate::settings::set_skill_storage_location(target)?;
            for app in AppType::all() {
                let _ = Self::sync_to_app_inner(db, &app);
            }
            return Ok(MigrationResult {
                migrated_count: 0,
                skipped_count: db.get_all_installed_skills()?.len(),
                errors: vec![],
            });
        }

        let skills = db.get_all_installed_skills()?;
        let mut result = MigrationResult {
            migrated_count: 0,
            skipped_count: 0,
            errors: vec![],
        };

        // Phase 1: stage and verify everything; nothing visible changes yet.
        let mut staged: Vec<(String, ssot::StagedDir)> = Vec::new();
        let mut moved_dirs: Vec<String> = Vec::new();
        let mut failures: Vec<String> = Vec::new();
        for skill in skills.values() {
            let src = old_dir.join(&skill.directory);
            let dst = new_dir.join(&skill.directory);

            if !src.is_dir() {
                log::warn!(
                    "Skill {} is missing from {}; nothing to migrate",
                    skill.directory,
                    old_dir.display()
                );
                result.skipped_count += 1;
                continue;
            }
            let src_hash = match Self::compute_dir_hash(&src) {
                Ok(h) => h,
                Err(e) => {
                    failures.push(format!("{}: {e}", skill.directory));
                    continue;
                }
            };
            if dst.exists() || Self::is_symlink(&dst) {
                match Self::compute_dir_hash(&dst) {
                    Ok(h) if h == src_hash => {
                        // Identical copy already there: adopt it, drop the old one later.
                        moved_dirs.push(skill.directory.clone());
                        result.skipped_count += 1;
                    }
                    _ => failures.push(format!(
                        "{}: conflict — {} already exists with different content",
                        skill.directory,
                        dst.display()
                    )),
                }
                continue;
            }
            match ssot::stage(&src, &new_dir, &skill.directory) {
                Ok(dir) => {
                    let verified = dir.path().join("SKILL.md").is_file()
                        == src.join("SKILL.md").is_file()
                        && Self::compute_dir_hash(dir.path()).ok().as_deref()
                            == Some(src_hash.as_str());
                    if verified {
                        staged.push((skill.directory.clone(), dir));
                    } else {
                        failures.push(format!(
                            "{}: staged copy does not match the original",
                            skill.directory
                        ));
                    }
                }
                Err(e) => failures.push(format!("{}: {e:#}", skill.directory)),
            }
        }
        if !failures.is_empty() {
            drop(staged);
            return Err(anyhow!(
                "Skill storage migration aborted, nothing was changed: {}",
                failures.join("; ")
            ));
        }

        // Phase 2: marker first, then move staged copies into place, then switch.
        let marker = StorageMigrationMarker {
            from: current,
            to: target,
            created: staged.iter().map(|(name, _)| name.clone()).collect(),
            moved: moved_dirs
                .iter()
                .cloned()
                .chain(staged.iter().map(|(name, _)| name.clone()))
                .collect(),
        };
        Self::write_migration_marker(db, &marker)?;

        let mut committed: Vec<PathBuf> = Vec::new();
        for (name, dir) in staged {
            let dst = new_dir.join(&name);
            if let Err(e) = ssot::commit(dir, &dst, || Ok(())) {
                for path in &committed {
                    let _ = fs::remove_dir_all(path);
                }
                let _ = db.delete_setting(STORAGE_MIGRATION_MARKER_KEY);
                return Err(anyhow!(
                    "Skill storage migration aborted, nothing was changed: {name}: {e:#}"
                ));
            }
            committed.push(dst);
            result.migrated_count += 1;
        }

        if let Err(e) = crate::settings::set_skill_storage_location(target) {
            for path in &committed {
                let _ = fs::remove_dir_all(path);
            }
            let _ = db.delete_setting(STORAGE_MIGRATION_MARKER_KEY);
            return Err(e.into());
        }

        // Phase 3: relink, then remove the old copies.
        result.errors.extend(Self::finish_storage_migration(
            db, &old_dir, &new_dir, &marker,
        ));

        log::info!(
            "Skill 存储迁移完成: {} 迁移, {} 跳过, {} 错误",
            result.migrated_count,
            result.skipped_count,
            result.errors.len()
        );

        Ok(result)
    }

    /// Relink every app to the new root, delete old copies whose new copy is in
    /// place, and clear the marker. Returns non-fatal errors.
    fn finish_storage_migration(
        db: &Arc<Database>,
        old_dir: &Path,
        new_dir: &Path,
        marker: &StorageMigrationMarker,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for app in AppType::all() {
            if let Err(e) = Self::sync_to_app_inner(db, &app) {
                errors.push(format!("{}: {e:#}", app.as_str()));
            }
        }
        for name in &marker.moved {
            let old = old_dir.join(name);
            let new = new_dir.join(name);
            // Never delete a path that is the new copy itself.
            if Self::same_dir(&old, &new) {
                continue;
            }
            if old.exists() && new.join("SKILL.md").is_file() {
                if let Err(e) = fs::remove_dir_all(&old) {
                    log::warn!(
                        "Skill {name} moved to new storage but old copy {} could not be removed: {e}",
                        old.display()
                    );
                }
            }
        }
        if let Err(e) = db.delete_setting(STORAGE_MIGRATION_MARKER_KEY) {
            errors.push(format!("failed to clear migration marker: {e}"));
        }
        errors
    }

    /// Startup recovery for a storage migration that was interrupted (CCS-141).
    ///
    /// - Setting still on the old root: roll back by removing the copies the
    ///   migration created under the new root; the originals were never touched.
    /// - Setting already on the new root: finish relinking and old-copy cleanup.
    ///
    /// Leftover staging directories are swept from both roots. Returns `true`
    /// when a marker was found and handled.
    pub fn recover_interrupted_storage_migration(db: &Arc<Database>) -> Result<bool> {
        let _lock = Self::lock_mutations();
        let Some(raw) = db.get_setting(STORAGE_MIGRATION_MARKER_KEY)? else {
            return Ok(false);
        };
        let marker: StorageMigrationMarker = match serde_json::from_str(&raw) {
            Ok(m) => m,
            Err(e) => {
                log::warn!("Discarding unreadable skill migration marker: {e}");
                db.delete_setting(STORAGE_MIGRATION_MARKER_KEY)?;
                return Ok(true);
            }
        };
        let from_dir = Self::ssot_dir_for(marker.from);
        let to_dir = Self::ssot_dir_for(marker.to);
        ssot::sweep_leftovers(&from_dir);
        ssot::sweep_leftovers(&to_dir);

        let current = crate::settings::get_skill_storage_location();
        if current == marker.to {
            let errors = Self::finish_storage_migration(db, &from_dir, &to_dir, &marker);
            for e in errors {
                log::warn!("Skill storage migration recovery: {e}");
            }
            log::info!("Finished an interrupted skill storage migration");
        } else {
            for name in &marker.created {
                let created = to_dir.join(name);
                let original = from_dir.join(name);
                // Only drop the new copy while the original is still intact
                // and is a different directory.
                if created.exists()
                    && original.join("SKILL.md").is_file()
                    && !Self::same_dir(&created, &original)
                {
                    if let Err(e) = fs::remove_dir_all(&created) {
                        log::warn!("Failed to roll back {}: {e}", created.display());
                    }
                }
            }
            db.delete_setting(STORAGE_MIGRATION_MARKER_KEY)?;
            log::info!("Rolled back an interrupted skill storage migration");
        }
        Ok(true)
    }

    /// Undo skill swaps a crash cut short, in the current SSOT and in every
    /// app's skills directory (CCS-246): a skill whose only copy was left set
    /// aside is put back, and staging copies are deleted. Installs, updates,
    /// restores and copy-mode syncs all swap, so startup runs this whether or
    /// not a storage migration was interrupted.
    pub fn sweep_interrupted_swaps() {
        let _lock = Self::lock_mutations();
        let mut roots = vec![Self::ssot_dir_for(
            crate::settings::get_skill_storage_location(),
        )];
        for app in AppType::all() {
            match Self::get_app_skills_dir(&app) {
                Ok(dir) => roots.push(dir),
                Err(e) => log::warn!("Cannot resolve the {} skills dir: {e}", app.as_str()),
            }
        }
        for root in &roots {
            ssot::sweep_leftovers(root);
        }
    }

    pub fn list_backups() -> Result<Vec<SkillBackupEntry>> {
        let backup_dir = Self::get_backup_dir()?;
        let mut entries = Vec::new();

        for entry in fs::read_dir(&backup_dir)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    log::warn!("读取 Skill 备份目录项失败: {err}");
                    continue;
                }
            };
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            match Self::read_backup_metadata(&path) {
                // Update backups belong to skills that are still installed (CCS-257).
                Ok(metadata) if metadata.kind == SkillBackupKind::Update => {}
                Ok(metadata) => entries.push(SkillBackupEntry {
                    backup_id: entry.file_name().to_string_lossy().to_string(),
                    backup_path: path.to_string_lossy().to_string(),
                    created_at: metadata.backup_created_at,
                    skill: metadata.skill,
                }),
                Err(err) => {
                    log::warn!("解析 Skill 备份失败 {}: {err:#}", path.display());
                }
            }
        }

        entries.sort_by_key(|entry| std::cmp::Reverse(entry.created_at));
        Ok(entries)
    }

    pub fn delete_backup(backup_id: &str) -> Result<()> {
        let backup_path = Self::backup_path_for_id(backup_id)?;
        let metadata = fs::symlink_metadata(&backup_path)
            .with_context(|| format!("failed to access {}", backup_path.display()))?;

        if !metadata.is_dir() {
            return Err(anyhow!(
                "Skill backup is not a directory: {}",
                backup_path.display()
            ));
        }

        fs::remove_dir_all(&backup_path)
            .with_context(|| format!("failed to delete {}", backup_path.display()))?;

        log::info!("Skill 备份已删除: {}", backup_path.display());
        Ok(())
    }

    pub fn restore_from_backup(
        db: &Arc<Database>,
        backup_id: &str,
        current_app: &AppType,
    ) -> Result<InstalledSkill> {
        let _lock = Self::lock_mutations();
        let backup_path = Self::backup_path_for_id(backup_id)?;
        let metadata = Self::read_backup_metadata(&backup_path)?;
        let backup_skill_dir = backup_path.join("skill");
        if !backup_skill_dir.join("SKILL.md").exists() {
            return Err(anyhow!(
                "Skill backup is invalid or missing SKILL.md: {}",
                backup_path.display()
            ));
        }

        let existing_skills = db.get_all_installed_skills()?;
        if existing_skills.contains_key(&metadata.skill.id)
            || existing_skills.values().any(|skill| {
                skill
                    .directory
                    .eq_ignore_ascii_case(&metadata.skill.directory)
            })
        {
            return Err(anyhow!(
                "Skill already exists, please uninstall the current one first: {}",
                metadata.skill.directory
            ));
        }

        let ssot_dir = Self::get_ssot_dir()?;
        let restore_path = ssot_dir.join(&metadata.skill.directory);
        if restore_path.exists() || Self::is_symlink(&restore_path) {
            return Err(anyhow!(
                "Restore target already exists: {}",
                restore_path.display()
            ));
        }

        let mut restored_skill = metadata.skill;
        restored_skill.installed_at = Utc::now().timestamp();
        restored_skill.apps = SkillApps::only(current_app);
        restored_skill.updated_at = 0;

        // Staged, then swapped in; any later failure takes it out again so the
        // restore can be retried (CCS-147).
        let staged = ssot::stage(&backup_skill_dir, &ssot_dir, &restored_skill.directory)?;
        restored_skill.content_hash = Self::compute_dir_hash(staged.path()).ok();
        ssot::commit(staged, &restore_path, || {
            db.save_skill(&restored_skill)?;
            if !restored_skill.apps.is_empty() {
                if let Err(err) = Self::sync_to_app_dir(&restored_skill.directory, current_app) {
                    let _ = db.delete_skill(&restored_skill.id);
                    return Err(err);
                }
            }
            Ok(())
        })?;

        log::info!(
            "Skill {} 已从备份恢复到 {}",
            restored_skill.name,
            restore_path.display()
        );

        Ok(restored_skill)
    }

    /// 切换应用启用状态
    ///
    /// 启用：复制到应用目录
    /// 禁用：从应用目录删除
    pub fn toggle_app(db: &Arc<Database>, id: &str, app: &AppType, enabled: bool) -> Result<()> {
        // 读改写全程持锁：并发切换同一 skill 的不同应用时不会丢失标志（CCS-230）
        let _lock = Self::lock_mutations();
        // 获取当前 skill
        let mut skill = db
            .get_installed_skill(id)?
            .ok_or_else(|| anyhow!("Skill not found: {id}"))?;

        // 更新状态
        skill.apps.set_enabled_for(app, enabled);

        // 同步文件
        if enabled {
            Self::sync_to_app_dir(&skill.directory, app)?;
        } else {
            Self::remove_from_app(&skill.directory, app)?;
        }

        // 更新数据库
        db.update_skill_apps(id, &skill.apps)?;

        log::info!("Skill {} 的 {:?} 状态已更新为 {}", skill.name, app, enabled);

        Ok(())
    }

    /// 扫描未管理的 Skills
    ///
    /// 扫描各应用目录，找出未被 CC Switch 管理的 Skills
    pub fn scan_unmanaged(db: &Arc<Database>) -> Result<Vec<UnmanagedSkill>> {
        let managed_skills = db.get_all_installed_skills()?;
        let managed_dirs: HashSet<String> = managed_skills
            .values()
            .map(|s| s.directory.clone())
            .collect();

        // 收集所有待扫描的目录及其来源标签
        let mut scan_sources: Vec<(PathBuf, String)> = Vec::new();
        for app in AppType::all() {
            if let Ok(d) = Self::get_app_skills_dir(&app) {
                scan_sources.push((d, app.as_str().to_string()));
            }
        }
        if let Some(agents_dir) = get_agents_skills_dir() {
            scan_sources.push((agents_dir, "agents".to_string()));
        }
        if let Ok(ssot_dir) = Self::get_ssot_dir() {
            scan_sources.push((ssot_dir, "cc-switch".to_string()));
        }

        let mut unmanaged: HashMap<String, UnmanagedSkill> = HashMap::new();

        for (scan_dir, label) in &scan_sources {
            let entries = match fs::read_dir(scan_dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().to_string();
                if dir_name.starts_with('.') || managed_dirs.contains(&dir_name) {
                    continue;
                }

                let skill_md = path.join("SKILL.md");
                if !skill_md.exists() {
                    continue;
                }
                let (name, description) = Self::read_skill_name_desc(&skill_md, &dir_name);

                unmanaged
                    .entry(dir_name.clone())
                    .and_modify(|s| s.found_in.push(label.clone()))
                    .or_insert(UnmanagedSkill {
                        directory: dir_name,
                        name,
                        description,
                        found_in: vec![label.clone()],
                        path: path.display().to_string(),
                    });
            }
        }

        Ok(unmanaged.into_values().collect())
    }

    /// 从应用目录导入 Skills
    ///
    /// 将未管理的 Skills 导入到 CC Switch 统一管理
    pub fn import_from_apps(
        db: &Arc<Database>,
        imports: Vec<ImportSkillSelection>,
    ) -> Result<Vec<InstalledSkill>> {
        let _lock = Self::lock_mutations();
        let ssot_dir = Self::get_ssot_dir()?;
        let agents_lock = parse_agents_lock();
        let mut imported = Vec::new();

        // 将 lock 文件中发现的仓库保存到 skill_repos
        save_repos_from_lock(
            db,
            &agents_lock,
            imports.iter().map(|selection| selection.directory.as_str()),
        );

        // 收集所有候选搜索目录
        let mut search_sources: Vec<(PathBuf, String)> = Vec::new();
        for app in AppType::all() {
            if let Ok(d) = Self::get_app_skills_dir(&app) {
                search_sources.push((d, app.as_str().to_string()));
            }
        }
        if let Some(agents_dir) = get_agents_skills_dir() {
            search_sources.push((agents_dir, "agents".to_string()));
        }
        search_sources.push((ssot_dir.clone(), "cc-switch".to_string()));

        for selection in imports {
            let dir_name = selection.directory;
            // 在所有候选目录中查找
            let mut source_path: Option<PathBuf> = None;

            for (base, label) in &search_sources {
                let skill_path = base.join(&dir_name);
                if skill_path.exists() {
                    if source_path.is_none() {
                        source_path = Some(skill_path);
                    }
                    log::debug!("Skill '{dir_name}' found in source '{label}'");
                }
            }

            let source = match source_path {
                Some(p) => p,
                None => continue,
            };
            if !source.join("SKILL.md").exists() {
                log::warn!(
                    "Skip importing '{}' because source '{}' has no SKILL.md",
                    dir_name,
                    source.display()
                );
                continue;
            }

            // 复制到 SSOT：以实际选中的来源为准（应用目录优先），
            // SSOT 中内容不同的旧副本先备份再替换，避免陈旧副本在下次同步时覆盖应用目录
            let dest = ssot_dir.join(&dir_name);
            let skill = Self::materialize_into_ssot(&source, &dest, &dir_name, || {
                // 解析元数据
                let skill_md = dest.join("SKILL.md");
                let (name, description) = Self::read_skill_name_desc(&skill_md, &dir_name);

                // 从 lock 文件提取仓库信息
                let (id, repo_owner, repo_name, repo_branch, readme_url) =
                    build_repo_info_from_lock(&agents_lock, &dir_name);

                // 启用状态仅信任用户本次显式选择，不再根据“在哪些位置找到”自动推断。
                let skill = InstalledSkill {
                    id,
                    name,
                    description,
                    directory: dir_name.clone(),
                    repo_owner,
                    repo_name,
                    repo_branch,
                    readme_url,
                    apps: selection.apps.clone(),
                    installed_at: chrono::Utc::now().timestamp(),
                    content_hash: Self::compute_dir_hash(&dest).ok(),
                    updated_at: 0,
                };
                db.save_skill(&skill)?;
                Ok(skill)
            })?;

            imported.push(skill);
        }

        log::info!("成功导入 {} 个 Skills", imported.len());

        Ok(imported)
    }

    // ========== 文件同步方法 ==========

    /// 创建符号链接（跨平台）
    ///
    /// - Unix: 使用 std::os::unix::fs::symlink
    /// - Windows: 使用 std::os::windows::fs::symlink_dir
    #[cfg(unix)]
    fn create_symlink(src: &Path, dest: &Path) -> Result<()> {
        std::os::unix::fs::symlink(src, dest)
            .with_context(|| format!("创建符号链接失败: {} -> {}", src.display(), dest.display()))
    }

    #[cfg(windows)]
    fn create_symlink(src: &Path, dest: &Path) -> Result<()> {
        std::os::windows::fs::symlink_dir(src, dest)
            .with_context(|| format!("创建符号链接失败: {} -> {}", src.display(), dest.display()))
    }

    /// 检查路径是否为符号链接
    fn is_symlink(path: &Path) -> bool {
        path.symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }

    /// 获取当前同步方式配置
    fn get_sync_method() -> SyncMethod {
        crate::settings::get_skill_sync_method()
    }

    /// 同步 Skill 到应用目录（使用 symlink 或 copy）
    ///
    /// 根据配置和平台选择最佳同步方式：
    /// - Auto: 优先尝试 symlink，失败时回退到 copy
    /// - Symlink: 仅使用 symlink
    /// - Copy: 仅使用文件复制
    pub fn sync_to_app_dir(directory: &str, app: &AppType) -> Result<()> {
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(());
        }

        let ssot_dir = Self::get_ssot_dir()?;
        let source = ssot_dir.join(directory);

        Self::validate_sync_source_dir(&source, directory)?;

        let app_dir = Self::get_app_skills_dir(app)?;
        fs::create_dir_all(&app_dir)?;

        let dest = app_dir.join(directory);

        let sync_method = Self::get_sync_method();

        match sync_method {
            SyncMethod::Auto => {
                if dest.exists() && !Self::is_symlink(&dest) {
                    Self::replace_dest_with_copy(&source, &dest, directory)?;
                    log::debug!("Skill {directory} 已通过复制同步到 {app:?}");
                    return Ok(());
                }

                if Self::is_symlink(&dest) {
                    Self::remove_path(&dest)?;
                }

                // 优先尝试 symlink
                match Self::create_symlink(&source, &dest) {
                    Ok(()) => {
                        log::debug!("Skill {directory} 已通过 symlink 同步到 {app:?}");
                        return Ok(());
                    }
                    Err(err) => {
                        log::warn!(
                            "Symlink 创建失败，将回退到文件复制: {} -> {}. 错误: {err:#}",
                            source.display(),
                            dest.display()
                        );
                    }
                }
                // Fallback 到 copy
                Self::replace_dest_with_copy(&source, &dest, directory)?;
                log::debug!("Skill {directory} 已通过复制同步到 {app:?}");
            }
            SyncMethod::Symlink => {
                if dest.exists() || Self::is_symlink(&dest) {
                    Self::remove_path(&dest)?;
                }
                Self::create_symlink(&source, &dest)?;
                log::debug!("Skill {directory} 已通过 symlink 同步到 {app:?}");
            }
            SyncMethod::Copy => {
                Self::replace_dest_with_copy(&source, &dest, directory)?;
                log::debug!("Skill {directory} 已通过复制同步到 {app:?}");
            }
        }

        Ok(())
    }

    /// 复制 Skill 到应用目录（保留用于向后兼容）
    #[deprecated(note = "请使用 sync_to_app_dir() 代替")]
    pub fn copy_to_app(directory: &str, app: &AppType) -> Result<()> {
        Self::sync_to_app_dir(directory, app)
    }

    /// 删除路径（支持 symlink 和真实目录）
    fn remove_path(path: &Path) -> Result<()> {
        if Self::is_symlink(path) {
            // 符号链接：仅删除链接本身，不影响源文件
            #[cfg(unix)]
            fs::remove_file(path)?;
            #[cfg(windows)]
            fs::remove_dir(path)?; // Windows 的目录 symlink 需要用 remove_dir
        } else if path.is_dir() {
            // 真实目录：递归删除
            fs::remove_dir_all(path)?;
        } else if path.exists() {
            // 普通文件
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn validate_sync_source_dir(source: &Path, directory: &str) -> Result<()> {
        if !source.is_dir() {
            return Err(anyhow!("Skill 不存在于 SSOT: {directory}"));
        }

        let manifest = source.join("SKILL.md");
        if !manifest.is_file() {
            return Err(anyhow!(
                "Skill 源目录缺少 SKILL.md，拒绝同步以避免覆盖目标目录: {}",
                source.display()
            ));
        }

        Ok(())
    }

    fn replace_dest_with_copy(source: &Path, dest: &Path, directory: &str) -> Result<()> {
        Self::validate_sync_source_dir(source, directory)?;

        ssot::replace(source, dest)
            .with_context(|| format!("替换 Skill 目录失败: {}", dest.display()))
    }

    /// 判断路径是否为指向 SSOT 目录内的符号链接。
    fn is_symlink_to_ssot(path: &Path, ssot_dir: &Path) -> bool {
        if !Self::is_symlink(path) {
            return false;
        }

        let Ok(target) = fs::read_link(path) else {
            return false;
        };

        if target.is_absolute() && target.starts_with(ssot_dir) {
            return true;
        }

        let resolved = path
            .parent()
            .map(|parent| parent.join(&target))
            .unwrap_or(target.clone());

        let canonical_ssot = ssot_dir
            .canonicalize()
            .unwrap_or_else(|_| ssot_dir.to_path_buf());
        let canonical_target = resolved.canonicalize().unwrap_or(resolved);

        canonical_target.starts_with(&canonical_ssot)
    }

    /// 从应用目录删除 Skill（支持 symlink 和真实目录）
    pub fn remove_from_app(directory: &str, app: &AppType) -> Result<()> {
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(());
        }

        let app_dir = Self::get_app_skills_dir(app)?;
        let skill_path = app_dir.join(directory);

        if skill_path.exists() || Self::is_symlink(&skill_path) {
            Self::remove_path(&skill_path)?;
            log::debug!("Skill {directory} 已从 {app:?} 删除");
        }

        Ok(())
    }

    /// 同步所有已启用的 Skills 到指定应用
    pub fn sync_to_app(db: &Arc<Database>, app: &AppType) -> Result<()> {
        let _lock = Self::lock_mutations();
        Self::sync_to_app_inner(db, app)
    }

    /// [`Self::sync_to_app`] for a caller that already holds the skill
    /// mutation lock.
    fn sync_to_app_inner(db: &Arc<Database>, app: &AppType) -> Result<()> {
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(());
        }

        let skills = db.get_all_installed_skills()?;
        let ssot_dir = Self::get_ssot_dir()?;
        let app_dir = Self::get_app_skills_dir(app)?;

        let indexed_skills: HashMap<String, &InstalledSkill> = skills
            .values()
            .map(|skill| (skill.directory.to_lowercase(), skill))
            .collect();

        // Best effort (CCS-141): one bad entry must not stop the rest from being
        // linked. Every failure is collected and reported at the end.
        let mut failures: Vec<String> = Vec::new();

        if app_dir.exists() {
            for entry in fs::read_dir(&app_dir)? {
                let entry = match entry {
                    Ok(e) => e,
                    Err(e) => {
                        failures.push(format!("{}: {e}", app_dir.display()));
                        continue;
                    }
                };
                let path = entry.path();
                let dir_name = entry.file_name().to_string_lossy().to_string();

                if dir_name.starts_with('.') {
                    continue;
                }

                let stale = match indexed_skills.get(&dir_name.to_lowercase()) {
                    Some(skill) => !skill.apps.is_enabled_for(app),
                    None => Self::is_symlink_to_ssot(&path, &ssot_dir),
                };
                if stale {
                    if let Err(e) = Self::remove_path(&path) {
                        failures.push(format!("{dir_name}: {e:#}"));
                    }
                }
            }
        }

        let mut enabled: Vec<&InstalledSkill> = skills
            .values()
            .filter(|skill| skill.apps.is_enabled_for(app))
            .collect();
        enabled.sort_by(|a, b| a.directory.cmp(&b.directory));
        for skill in enabled {
            if let Err(e) = Self::sync_to_app_dir(&skill.directory, app) {
                failures.push(format!("{}: {e:#}", skill.directory));
            }
        }

        if failures.is_empty() {
            Ok(())
        } else {
            Err(anyhow!(
                "Failed to sync {} skill(s) to {}: {}",
                failures.len(),
                app.as_str(),
                failures.join("; ")
            ))
        }
    }

    // ========== 发现功能（保留原有逻辑）==========

    /// 列出所有可发现的技能（从仓库获取）
    pub async fn discover_available(
        &self,
        repos: Vec<SkillRepo>,
    ) -> Result<Vec<DiscoverableSkill>> {
        let mut skills = Vec::new();

        // 仅使用启用的仓库
        let enabled_repos: Vec<SkillRepo> = repos.into_iter().filter(|repo| repo.enabled).collect();

        let fetch_tasks = enabled_repos
            .iter()
            .map(|repo| self.fetch_repo_skills(repo));

        let results: Vec<Result<Vec<DiscoverableSkill>>> =
            futures::future::join_all(fetch_tasks).await;

        for (repo, result) in enabled_repos.into_iter().zip(results) {
            match result {
                Ok(repo_skills) => skills.extend(repo_skills),
                Err(e) => log::warn!("获取仓库 {}/{} 技能失败: {}", repo.owner, repo.name, e),
            }
        }

        // 去重并排序
        Self::deduplicate_discoverable_skills(&mut skills);
        skills.sort_by_key(|skill| skill.name.to_lowercase());

        Ok(skills)
    }

    /// 列出所有技能（兼容旧 API）
    pub async fn list_skills(
        &self,
        repos: Vec<SkillRepo>,
        db: &Arc<Database>,
    ) -> Result<Vec<Skill>> {
        // 获取可发现的技能
        let discoverable = self.discover_available(repos).await?;

        // 获取已安装的技能
        let installed = db.get_all_installed_skills()?;
        let installed_dirs: HashSet<String> =
            installed.values().map(|s| s.directory.clone()).collect();

        // 转换为 Skill 格式
        let mut skills: Vec<Skill> = discoverable
            .into_iter()
            .map(|d| {
                let install_name = Path::new(&d.directory)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| d.directory.clone());

                Skill {
                    key: d.key,
                    name: d.name,
                    description: d.description,
                    directory: d.directory,
                    readme_url: d.readme_url,
                    installed: installed_dirs.contains(&install_name),
                    repo_owner: Some(d.repo_owner),
                    repo_name: Some(d.repo_name),
                    repo_branch: Some(d.repo_branch),
                }
            })
            .collect();

        // 添加本地已安装但不在仓库中的技能
        for skill in installed.values() {
            let already_in_list = skills.iter().any(|s| {
                let s_install_name = Path::new(&s.directory)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| s.directory.clone());
                s_install_name == skill.directory
            });

            if !already_in_list {
                skills.push(Skill {
                    key: skill.id.clone(),
                    name: skill.name.clone(),
                    description: skill.description.clone().unwrap_or_default(),
                    directory: skill.directory.clone(),
                    readme_url: skill.readme_url.clone(),
                    installed: true,
                    repo_owner: skill.repo_owner.clone(),
                    repo_name: skill.repo_name.clone(),
                    repo_branch: skill.repo_branch.clone(),
                });
            }
        }

        skills.sort_by_key(|skill| skill.name.to_lowercase());

        Ok(skills)
    }

    /// 从仓库获取技能列表
    async fn fetch_repo_skills(&self, repo: &SkillRepo) -> Result<Vec<DiscoverableSkill>> {
        let (temp_dir, resolved_branch) =
            timeout(std::time::Duration::from_secs(60), self.download_repo(repo))
                .await
                .map_err(|_| {
                    anyhow!(format_skill_error(
                        "DOWNLOAD_TIMEOUT",
                        &[
                            ("owner", &repo.owner),
                            ("name", &repo.name),
                            ("timeout", "60")
                        ],
                        Some("checkNetwork"),
                    ))
                })??;

        let mut skills = Vec::new();
        let scan_dir = temp_dir.clone();
        let mut resolved_repo = repo.clone();
        resolved_repo.branch = resolved_branch;
        self.scan_dir_recursive(&scan_dir, &scan_dir, &resolved_repo, &mut skills)?;

        let _ = fs::remove_dir_all(&temp_dir);

        Ok(skills)
    }

    /// 递归扫描目录查找 SKILL.md
    fn scan_dir_recursive(
        &self,
        current_dir: &Path,
        base_dir: &Path,
        repo: &SkillRepo,
        skills: &mut Vec<DiscoverableSkill>,
    ) -> Result<()> {
        let skill_md = current_dir.join("SKILL.md");

        if skill_md.exists() {
            let directory = if current_dir == base_dir {
                repo.name.clone()
            } else {
                current_dir
                    .strip_prefix(base_dir)
                    .unwrap_or(current_dir)
                    .to_string_lossy()
                    .replace('\\', "/")
            };

            let doc_path = skill_md
                .strip_prefix(base_dir)
                .unwrap_or(skill_md.as_path())
                .to_string_lossy()
                .replace('\\', "/");

            if let Ok(skill) =
                self.build_skill_from_metadata(&skill_md, &directory, &doc_path, repo)
            {
                skills.push(skill);
            }

            return Ok(());
        }

        for entry in fs::read_dir(current_dir)? {
            let entry = entry?;
            let path = entry.path();

            if path.is_dir() {
                self.scan_dir_recursive(&path, base_dir, repo, skills)?;
            }
        }

        Ok(())
    }

    /// 从 SKILL.md 构建技能对象
    fn build_skill_from_metadata(
        &self,
        skill_md: &Path,
        directory: &str,
        doc_path: &str,
        repo: &SkillRepo,
    ) -> Result<DiscoverableSkill> {
        let meta = self.parse_skill_metadata(skill_md)?;

        Ok(DiscoverableSkill {
            key: format!("{}/{}:{}", repo.owner, repo.name, directory),
            name: meta.name.unwrap_or_else(|| directory.to_string()),
            description: meta.description.unwrap_or_default(),
            directory: directory.to_string(),
            readme_url: Some(Self::build_skill_doc_url(
                &repo.owner,
                &repo.name,
                &repo.branch,
                doc_path,
            )),
            repo_owner: repo.owner.clone(),
            repo_name: repo.name.clone(),
            repo_branch: repo.branch.clone(),
        })
    }

    /// 解析技能元数据
    fn parse_skill_metadata(&self, path: &Path) -> Result<SkillMetadata> {
        Self::parse_skill_metadata_static(path)
    }

    /// 静态方法：解析技能元数据
    fn parse_skill_metadata_static(path: &Path) -> Result<SkillMetadata> {
        let content = fs::read_to_string(path)?;
        let content = content.trim_start_matches('\u{feff}');

        let parts: Vec<&str> = content.splitn(3, "---").collect();
        if parts.len() < 3 {
            return Ok(SkillMetadata {
                name: None,
                description: None,
            });
        }

        let front_matter = parts[1].trim();
        let meta: SkillMetadata = serde_norway::from_str(front_matter).unwrap_or(SkillMetadata {
            name: None,
            description: None,
        });

        Ok(meta)
    }

    /// 从 SKILL.md 读取名称和描述，不存在则用目录名兜底
    fn read_skill_name_desc(skill_md: &Path, fallback_name: &str) -> (String, Option<String>) {
        if skill_md.exists() {
            match Self::parse_skill_metadata_static(skill_md) {
                Ok(meta) => (
                    meta.name.unwrap_or_else(|| fallback_name.to_string()),
                    meta.description,
                ),
                Err(_) => (fallback_name.to_string(), None),
            }
        } else {
            (fallback_name.to_string(), None)
        }
    }

    /// 校验并规范化技能源路径（允许多级目录），拒绝路径穿越和绝对路径
    fn sanitize_skill_source_path(raw: &str) -> Option<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        let mut normalized = PathBuf::new();
        let mut has_component = false;

        for component in Path::new(trimmed).components() {
            match component {
                Component::Normal(name) => {
                    let segment = name.to_string_lossy().trim().to_string();
                    if segment.is_empty() || segment == "." || segment == ".." {
                        return None;
                    }
                    normalized.push(segment);
                    has_component = true;
                }
                Component::CurDir
                | Component::ParentDir
                | Component::RootDir
                | Component::Prefix(_) => {
                    return None;
                }
            }
        }

        has_component.then_some(normalized)
    }

    /// 校验并规范化安装目录名（最终落盘目录名，仅单段）
    fn sanitize_install_name(raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        let path = Path::new(trimmed);
        let mut components = path.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) => {
                let normalized = name.to_string_lossy().trim().to_string();
                if normalized.is_empty()
                    || normalized == "."
                    || normalized == ".."
                    || normalized.starts_with('.')
                {
                    None
                } else {
                    Some(normalized)
                }
            }
            _ => None,
        }
    }

    /// 在目录树中查找名称匹配且包含 SKILL.md 的子目录
    ///
    /// 用于 skills.sh 安装回退：API 只返回 skillId（如 "find-skills"），
    /// 但实际文件可能在仓库子目录中（如 "skills/find-skills"）。
    fn find_skill_dir_by_name(root: &Path, target_name: &str) -> Option<PathBuf> {
        fn walk(dir: &Path, target: &str, depth: usize) -> Option<PathBuf> {
            if depth > 3 {
                return None;
            }
            let entries = fs::read_dir(dir).ok()?;
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if name_str.starts_with('.') {
                    continue;
                }
                if name_str.eq_ignore_ascii_case(target) && path.join("SKILL.md").exists() {
                    return Some(path);
                }
                if let Some(found) = walk(&path, target, depth + 1) {
                    return Some(found);
                }
            }
            None
        }
        walk(root, target_name, 0)
    }

    /// 将 discoverable skill 的目录信息重新解析为解压目录中的真实源目录。
    ///
    /// 兼容三种情况：
    /// 1. `skills/foo` 这类直接相对路径；
    /// 2. 仅持有安装名 `foo`，需要在仓库中递归查找真实目录；
    /// 3. 仓库根目录本身就是 skill，此时回退到解压根目录。
    fn resolve_skill_source_dir(root: &Path, raw_directory: &str) -> Option<PathBuf> {
        let source_rel = Self::sanitize_skill_source_path(raw_directory)?;
        let direct = root.join(&source_rel);
        if direct.is_dir() {
            return Some(direct);
        }

        let target_name = source_rel.file_name()?.to_string_lossy().to_string();
        if let Some(found) = Self::find_skill_dir_by_name(root, &target_name) {
            log::info!(
                "Skill directory '{}' not found at direct path, using fallback: {}",
                target_name,
                found.display()
            );
            return Some(found);
        }

        if root.is_dir() && root.join("SKILL.md").exists() {
            log::info!(
                "Skill directory '{}' not found, but SKILL.md exists at root, using repo root",
                target_name,
            );
            return Some(root.to_path_buf());
        }

        None
    }

    /// 去重技能列表（基于完整 key，不同仓库的同名 skill 分开显示）
    fn deduplicate_discoverable_skills(skills: &mut Vec<DiscoverableSkill>) {
        let mut seen = HashMap::new();
        skills.retain(|skill| {
            // 使用完整 key（owner/repo:directory）作为唯一标识
            // 这样不同仓库的同名 skill 会分开显示
            let unique_key = skill.key.to_lowercase();
            if let std::collections::hash_map::Entry::Vacant(e) = seen.entry(unique_key) {
                e.insert(true);
                true
            } else {
                false
            }
        });
    }

    /// 下载仓库
    ///
    /// 每次分支尝试都使用独立的临时目录；失败（含超时导致的 future 被丢弃）时临时目录
    /// 随 `TempDir` 一起删除，只有成功时才保留并交给调用方清理。
    async fn download_repo(&self, repo: &SkillRepo) -> Result<(PathBuf, String)> {
        self.download_repo_from(&github_base(), repo).await
    }

    async fn download_repo_from(
        &self,
        base: &url::Url,
        repo: &SkillRepo,
    ) -> Result<(PathBuf, String)> {
        skill_archive::validate_repo_segment("owner", &repo.owner).map_err(anyhow::Error::msg)?;
        skill_archive::validate_repo_segment("name", &repo.name).map_err(anyhow::Error::msg)?;

        let mut branches = Vec::new();
        if !repo.branch.is_empty()
            && !repo.branch.eq_ignore_ascii_case("HEAD")
            && skill_archive::validate_branch_name(&repo.branch).is_ok()
        {
            branches.push(repo.branch.as_str());
        }
        if !branches.contains(&"main") {
            branches.push("main");
        }
        if !branches.contains(&"master") {
            branches.push("master");
        }

        let mut last_error = None;
        for branch in branches {
            let url = skill_archive::build_archive_url(base, &repo.owner, &repo.name, branch)?;
            let temp_dir = tempfile::Builder::new()
                .prefix(SKILL_DOWNLOAD_TEMP_PREFIX)
                .tempdir()?;

            match self.download_and_extract(&url, temp_dir.path()).await {
                Ok(_) => {
                    return Ok((temp_dir.keep(), branch.to_string()));
                }
                Err(e) => {
                    // temp_dir 在此处被丢弃并删除
                    last_error = Some(e);
                    continue;
                }
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("所有分支下载失败")))
    }

    /// 仓库归档下载专用客户端：沿用全局代理配置，但只允许重定向到 GitHub 归档主机。
    fn archive_http_client() -> Result<reqwest::Client> {
        let policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                attempt.error("too many redirects")
            } else if skill_archive::is_allowed_archive_redirect(attempt.url()) {
                attempt.follow()
            } else {
                let host = attempt.url().host_str().unwrap_or_default().to_string();
                attempt.error(format!("redirect to disallowed host '{host}' refused"))
            }
        });
        let builder = reqwest::Client::builder()
            .redirect(policy)
            .timeout(std::time::Duration::from_secs(600))
            .connect_timeout(std::time::Duration::from_secs(30));
        let builder =
            crate::proxy::http_client::apply_current_proxy(builder).map_err(anyhow::Error::msg)?;
        Ok(builder.build()?)
    }

    /// 下载并解压 ZIP（流式写入临时文件，超出大小上限立即中止）
    async fn download_and_extract(&self, url: &url::Url, dest: &Path) -> Result<()> {
        let client = Self::archive_http_client()?;
        let mut response = client.get(url.clone()).send().await?;
        if !response.status().is_success() {
            let status = response.status().as_u16().to_string();
            return Err(anyhow::anyhow!(format_skill_error(
                "DOWNLOAD_FAILED",
                &[("status", &status)],
                match status.as_str() {
                    "403" => Some("http403"),
                    "404" => Some("http404"),
                    "429" => Some("http429"),
                    _ => Some("checkNetwork"),
                },
            )));
        }

        let limit = skill_archive::MAX_SKILL_ARCHIVE_DOWNLOAD_BYTES;
        if response.content_length().is_some_and(|len| len > limit) {
            return Err(skill_archive::download_too_large_error(limit));
        }

        let mut archive_file = tempfile::tempfile()?;
        let mut received: u64 = 0;
        while let Some(chunk) = response.chunk().await? {
            received = received.saturating_add(chunk.len() as u64);
            if received > limit {
                return Err(skill_archive::download_too_large_error(limit));
            }
            std::io::Write::write_all(&mut archive_file, &chunk)?;
        }
        std::io::Seek::rewind(&mut archive_file)?;

        let mut archive = zip::ZipArchive::new(archive_file)?;
        let extract_dest = dest.to_path_buf();
        run_blocking(move || {
            let extracted = skill_archive::extract_zip_safely(
                &mut archive,
                &extract_dest,
                true,
                skill_archive::ExtractLimits::default(),
            )?;

            // 解析 symlink，将目标内容复制到 symlink 位置（仅限仓库内）
            let mut budget = extracted.budget;
            Self::resolve_symlinks_in_dir(&extract_dest, &extracted.symlinks, &mut budget)
        })
        .await
    }

    /// 递归复制目录
    /// Plain recursive copy, for backups only. SSOT and app-dir writes go
    /// through [`ssot`] so they are staged and swapped in atomically.
    fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<()> {
        ssot::copy_tree(src, dest)
    }

    fn resolve_uninstall_backup_source(skill: &InstalledSkill) -> Result<Option<PathBuf>> {
        let ssot_path = Self::get_ssot_dir()?.join(&skill.directory);
        if ssot_path.is_dir() {
            return Ok(Some(ssot_path));
        }

        for app in AppType::all() {
            let app_dir = match Self::get_app_skills_dir(&app) {
                Ok(dir) => dir,
                Err(_) => continue,
            };
            let candidate = app_dir.join(&skill.directory);
            if candidate.is_dir() {
                return Ok(Some(candidate));
            }
        }

        Ok(None)
    }

    fn sanitize_backup_segment(segment: &str) -> String {
        let sanitized = segment
            .chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => c,
                _ => '-',
            })
            .collect::<String>()
            .trim_matches('-')
            .to_string();

        if sanitized.is_empty() {
            "skill".to_string()
        } else {
            sanitized
        }
    }

    /// Keep the newest [`SKILL_BACKUP_RETAIN_COUNT`] backups of `kind`.
    /// Backups whose metadata cannot be read count as uninstall backups.
    fn cleanup_old_skill_backups(dir: &Path, kind: SkillBackupKind) -> Result<()> {
        let mut entries = fs::read_dir(dir)?
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let metadata = entry.metadata().ok()?;
                if !metadata.is_dir() {
                    return None;
                }
                let backup_kind = Self::read_backup_metadata(&entry.path())
                    .map(|backup| backup.kind)
                    .unwrap_or_default();
                (backup_kind == kind).then(|| (entry.path(), metadata.modified().ok()))
            })
            .collect::<Vec<_>>();

        if entries.len() <= SKILL_BACKUP_RETAIN_COUNT {
            return Ok(());
        }

        entries.sort_by_key(|(_, modified)| *modified);
        let remove_count = entries.len().saturating_sub(SKILL_BACKUP_RETAIN_COUNT);

        for (path, _) in entries.into_iter().take(remove_count) {
            fs::remove_dir_all(&path)?;
        }

        Ok(())
    }

    fn backup_path_for_id(backup_id: &str) -> Result<PathBuf> {
        if backup_id.contains("..")
            || backup_id.contains('/')
            || backup_id.contains('\\')
            || backup_id.trim().is_empty()
        {
            return Err(anyhow!("Invalid backup id: {backup_id}"));
        }

        Ok(Self::get_backup_dir()?.join(backup_id))
    }

    fn read_backup_metadata(backup_path: &Path) -> Result<SkillBackupMetadata> {
        let metadata_path = backup_path.join("meta.json");
        let content = fs::read_to_string(&metadata_path)
            .with_context(|| format!("failed to read {}", metadata_path.display()))?;
        serde_json::from_str(&content)
            .with_context(|| format!("failed to parse {}", metadata_path.display()))
    }

    fn create_installed_skill_backup(
        skill: &InstalledSkill,
        kind: SkillBackupKind,
    ) -> Result<Option<PathBuf>> {
        let Some(source_path) = Self::resolve_uninstall_backup_source(skill)? else {
            log::warn!(
                "Skill {} 卸载前未找到可备份的目录，将跳过备份",
                skill.directory
            );
            return Ok(None);
        };

        Self::create_skill_backup(&source_path, skill, kind).map(Some)
    }

    /// Place `source` at the SSOT path `dest`, which no database row owns.
    ///
    /// - `dest` missing: copy `source`.
    /// - `dest` is `source`, or has identical content: keep it (verified adoption).
    /// - `dest` differs: back it up to skill-backups (restorable from the backup
    ///   dialog), then swap in a staged copy of `source`.
    ///
    /// `then` runs once `dest` holds the new content (e.g. the database write).
    /// If it fails, a copy placed here is taken out again and a replaced
    /// directory is put back, so a failed install leaves no partial directory.
    fn materialize_into_ssot<T>(
        source: &Path,
        dest: &Path,
        install_name: &str,
        then: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let root = dest
            .parent()
            .ok_or_else(|| anyhow!("Invalid skill destination: {}", dest.display()))?;
        if !dest.exists() && !Self::is_symlink(dest) {
            let staged = ssot::stage(source, root, install_name)?;
            return ssot::commit(staged, dest, then);
        }

        let same_path = match (source.canonicalize(), dest.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if same_path {
            return then();
        }

        if let (Ok(existing), Ok(incoming)) =
            (Self::compute_dir_hash(dest), Self::compute_dir_hash(source))
        {
            if existing == incoming {
                log::info!("Skill {install_name}: SSOT 中已有内容相同的目录，直接沿用");
                return then();
            }
        }

        let staged = ssot::stage(source, root, install_name)?;

        let backup_path = Self::back_up_displaced_dir(dest, install_name)?;
        log::info!(
            "Skill {install_name}: SSOT 中未受管理的同名目录内容不同，已备份到 {} 后替换",
            backup_path.display()
        );
        ssot::commit(staged, dest, then)
    }

    /// Copy `dest`, a directory of the skills root that no managed skill owns,
    /// into a skill-backups entry before an install replaces it.
    pub(crate) fn back_up_displaced_dir(dest: &Path, install_name: &str) -> Result<PathBuf> {
        let backup = Self::back_up_displaced_dir_unpruned(dest, install_name)?;
        Self::prune_skill_backups(SkillBackupKind::Uninstall);
        Ok(backup)
    }

    /// [`Self::back_up_displaced_dir`] for a cloud restore (CCS-207), which
    /// deletes the backup again if it rolls back: old backups are pruned only
    /// once it has committed ([`Self::prune_displaced_backups`]), so one it
    /// discards never pushes out another.
    pub(crate) fn back_up_displaced_dir_unpruned(
        dest: &Path,
        install_name: &str,
    ) -> Result<PathBuf> {
        let skill_md = dest.join("SKILL.md");
        let (name, description) = Self::read_skill_name_desc(&skill_md, install_name);
        let displaced = InstalledSkill {
            id: format!("local:{install_name}"),
            name,
            description,
            directory: install_name.to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: Utc::now().timestamp(),
            content_hash: Self::compute_dir_hash(dest).ok(),
            updated_at: 0,
        };
        // It was the only copy, so it is listed for restore like an
        // uninstalled skill (CCS-257 kinds).
        Self::write_skill_backup(dest, &displaced, SkillBackupKind::Uninstall).with_context(|| {
            format!(
                "failed to back up existing skill directory {} before replacing it",
                dest.display()
            )
        })
    }

    /// Copy `dest`, a plain file where a cloud restore is about to put a skill
    /// directory, next to the skill backups (CCS-207 follow-up). Not being a
    /// skill, the copy is neither listed for restore nor pruned. The caller
    /// makes sure `dest` is a plain file: copying opens it, and opening a
    /// FIFO blocks until something writes to it.
    pub(crate) fn back_up_displaced_file(dest: &Path, install_name: &str) -> Result<PathBuf> {
        let backup_path = Self::new_backup_path(&Self::get_backup_dir()?, install_name);
        fs::copy(dest, &backup_path).with_context(|| {
            format!(
                "failed to copy {} to {}",
                dest.display(),
                backup_path.display()
            )
        })?;
        Ok(backup_path)
    }

    /// Prune the backups [`Self::back_up_displaced_dir_unpruned`] adds to.
    pub(crate) fn prune_displaced_backups() {
        Self::prune_skill_backups(SkillBackupKind::Uninstall);
    }

    /// Keep the newest backups of `kind`; a failure is only logged.
    fn prune_skill_backups(kind: SkillBackupKind) {
        let pruned =
            Self::get_backup_dir().and_then(|dir| Self::cleanup_old_skill_backups(&dir, kind));
        if let Err(err) = pruned {
            log::warn!("清理旧 Skill 备份失败: {err:#}");
        }
    }

    /// A free `<timestamp>_<slug>[_n]` path under `backup_root`.
    fn new_backup_path(backup_root: &Path, directory: &str) -> PathBuf {
        let timestamp = Utc::now().format("%Y%m%d_%H%M%S");
        let slug = Self::sanitize_backup_segment(directory);
        let mut backup_path = backup_root.join(format!("{timestamp}_{slug}"));
        let mut counter = 1;
        while backup_path.exists() {
            backup_path = backup_root.join(format!("{timestamp}_{slug}_{counter}"));
            counter += 1;
        }
        backup_path
    }

    /// Copy `source_path` into a new skill-backups entry described by `skill`,
    /// then prune old backups of `kind`.
    fn create_skill_backup(
        source_path: &Path,
        skill: &InstalledSkill,
        kind: SkillBackupKind,
    ) -> Result<PathBuf> {
        let backup_path = Self::write_skill_backup(source_path, skill, kind)?;
        Self::prune_skill_backups(kind);
        Ok(backup_path)
    }

    /// Copy `source_path` into a new skill-backups entry described by `skill`.
    fn write_skill_backup(
        source_path: &Path,
        skill: &InstalledSkill,
        kind: SkillBackupKind,
    ) -> Result<PathBuf> {
        let source_path = source_path.to_path_buf();
        let backup_path = Self::new_backup_path(&Self::get_backup_dir()?, &skill.directory);

        let write_backup = || -> Result<()> {
            let skill_backup_dir = backup_path.join("skill");
            Self::copy_dir_recursive(&source_path, &skill_backup_dir)?;

            let metadata = SkillBackupMetadata {
                skill: skill.clone(),
                backup_created_at: Utc::now().timestamp(),
                source_path: source_path.to_string_lossy().to_string(),
                kind,
            };
            let metadata_path = backup_path.join("meta.json");
            let metadata_json = serde_json::to_string_pretty(&metadata)
                .context("failed to serialize skill backup metadata")?;
            fs::write(&metadata_path, metadata_json)
                .with_context(|| format!("failed to write {}", metadata_path.display()))?;
            Ok(())
        };

        if let Err(err) = write_backup() {
            let _ = fs::remove_dir_all(&backup_path);
            return Err(err);
        }

        log::info!("Skill {} 已备份到 {}", skill.name, backup_path.display());

        Ok(backup_path)
    }

    /// 解析 ZIP 中的符号链接：将目标内容复制到 symlink 位置
    ///
    /// GitHub ZIP 归档保留了 symlink 元数据，解压时可通过 `is_symlink()` 检测。
    /// 此方法将 symlink 解析为实际文件/目录内容（而非创建真实 symlink），
    /// 以确保跨平台兼容且 skill 内容自包含。
    fn resolve_symlinks_in_dir(
        base_dir: &Path,
        symlinks: &[(PathBuf, String)],
        budget: &mut skill_archive::ExtractBudget,
    ) -> Result<()> {
        // 规范化 base_dir（macOS 上 /tmp → /private/tmp，需保持一致）
        let canonical_base = base_dir
            .canonicalize()
            .unwrap_or_else(|_| base_dir.to_path_buf());

        for (link_path, target) in symlinks {
            // 计算 symlink 的父目录，然后拼接目标的相对路径
            let parent = link_path.parent().unwrap_or(base_dir);
            let resolved = parent.join(target);

            // 规范化路径（解析 .. 等）
            let resolved = match resolved.canonicalize() {
                Ok(p) => p,
                Err(_) => {
                    log::warn!(
                        "Symlink 目标不存在，跳过: {} -> {}",
                        link_path.display(),
                        target
                    );
                    continue;
                }
            };

            // 安全检查：确保目标在 base_dir 内（防止路径穿越）
            if !resolved.starts_with(&canonical_base) {
                log::warn!(
                    "Symlink 目标超出仓库范围，跳过: {} -> {}",
                    link_path.display(),
                    resolved.display()
                );
                continue;
            }

            // 复制目标内容到 symlink 位置
            if resolved.is_dir() {
                // 指向自身或祖先目录的目录 symlink 会把目录复制进自身（无限递归），跳过
                let link_location = parent
                    .canonicalize()
                    .unwrap_or_else(|_| parent.to_path_buf())
                    .join(link_path.file_name().unwrap_or_default());
                if link_location.starts_with(&resolved) {
                    log::warn!(
                        "Symlink 指向自身或祖先目录，跳过: {} -> {}",
                        link_path.display(),
                        resolved.display()
                    );
                    continue;
                }
                Self::copy_dir_with_budget(&resolved, link_path, budget)?;
            } else if resolved.is_file() {
                if let Some(parent) = link_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                budget.charge_entry()?;
                budget.charge_bytes(fs::metadata(&resolved)?.len())?;
                fs::copy(&resolved, link_path)?;
            }
        }
        Ok(())
    }

    /// 与 `copy_dir_recursive` 相同，但每个复制的条目与字节都记入解压预算。
    fn copy_dir_with_budget(
        src: &Path,
        dest: &Path,
        budget: &mut skill_archive::ExtractBudget,
    ) -> Result<()> {
        budget.charge_entry()?;
        fs::create_dir_all(dest)?;

        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            let dest_path = dest.join(entry.file_name());

            if path.is_dir() {
                Self::copy_dir_with_budget(&path, &dest_path, budget)?;
            } else {
                budget.charge_entry()?;
                budget.charge_bytes(entry.metadata()?.len())?;
                fs::copy(&path, &dest_path)?;
            }
        }

        Ok(())
    }

    // ========== 从 ZIP 文件安装 ==========

    /// 从本地 ZIP 文件安装 Skills
    ///
    /// 流程：
    /// 1. 解压 ZIP 到临时目录
    /// 2. 扫描目录查找包含 SKILL.md 的技能
    /// 3. 复制到 SSOT 并保存到数据库
    /// 4. 同步到当前应用目录
    pub fn install_from_zip(
        db: &Arc<Database>,
        zip_path: &Path,
        current_app: &AppType,
    ) -> Result<Vec<InstalledSkill>> {
        // 解压到临时目录
        let temp_dir = Self::extract_local_zip(zip_path)?;
        // 任何提前返回（包括 `?`）都会清理解压临时目录
        let _temp_cleanup = RemoveDirOnDrop(temp_dir.clone());

        // 扫描所有包含 SKILL.md 的目录
        let skill_dirs = Self::scan_skills_in_dir(&temp_dir)?;

        if skill_dirs.is_empty() {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(anyhow!(format_skill_error(
                "NO_SKILLS_IN_ZIP",
                &[],
                Some("checkZipContent"),
            )));
        }

        let _lock = Self::lock_mutations();
        let ssot_dir = Self::get_ssot_dir()?;
        let mut installed = Vec::new();
        let existing_skills = db.get_all_installed_skills()?;
        let zip_stem = zip_path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string());

        for skill_dir in skill_dirs {
            // 解析元数据（提前解析，用于确定安装名）
            let skill_md = skill_dir.join("SKILL.md");
            let meta = if skill_md.exists() {
                Self::parse_skill_metadata_static(&skill_md).ok()
            } else {
                None
            };

            // 获取目录名称作为安装名
            // 当 SKILL.md 在 ZIP 根目录时，skill_dir == temp_dir，
            // file_name() 会返回临时目录名（如 .tmpDZKGpF），需要回退到其他来源
            let install_name = {
                let dir_name = skill_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();

                if skill_dir == temp_dir || dir_name.is_empty() || dir_name.starts_with('.') {
                    // SKILL.md 在根目录：优先用元数据 name，否则用 ZIP 文件名
                    meta.as_ref()
                        .and_then(|m| m.name.as_deref())
                        .and_then(Self::sanitize_install_name)
                        .or_else(|| zip_stem.as_deref().and_then(Self::sanitize_install_name))
                } else {
                    Self::sanitize_install_name(&dir_name)
                        .or_else(|| {
                            meta.as_ref()
                                .and_then(|m| m.name.as_deref())
                                .and_then(Self::sanitize_install_name)
                        })
                        .or_else(|| zip_stem.as_deref().and_then(Self::sanitize_install_name))
                }
            };
            let install_name = match install_name {
                Some(name) => name,
                None => {
                    let _ = fs::remove_dir_all(&temp_dir);
                    return Err(anyhow!(format_skill_error(
                        "INVALID_SKILL_DIRECTORY",
                        &[("zip", &zip_path.display().to_string())],
                        Some("checkZipContent"),
                    )));
                }
            };

            // 检查是否已有同名 directory 的 skill
            let conflict = existing_skills
                .values()
                .find(|s| s.directory.eq_ignore_ascii_case(&install_name));

            if let Some(existing) = conflict {
                log::warn!(
                    "Skill directory '{}' already exists (from {}), skipping",
                    install_name,
                    existing.id
                );
                continue;
            }

            let (name, description) = match meta {
                Some(m) => (
                    m.name.unwrap_or_else(|| install_name.clone()),
                    m.description,
                ),
                None => (install_name.clone(), None),
            };

            // 复制到 SSOT（暂存后原子替换；记录/同步失败时撤回）
            let dest = ssot_dir.join(&install_name);
            let skill = Self::materialize_into_ssot(&skill_dir, &dest, &install_name, || {
                let skill = InstalledSkill {
                    id: format!("local:{install_name}"),
                    name,
                    description,
                    directory: install_name.clone(),
                    repo_owner: None,
                    repo_name: None,
                    repo_branch: None,
                    readme_url: None,
                    apps: SkillApps::only(current_app),
                    installed_at: chrono::Utc::now().timestamp(),
                    content_hash: Self::compute_dir_hash(&dest).ok(),
                    updated_at: 0,
                };
                db.save_skill(&skill)?;
                if let Err(err) = Self::sync_to_app_dir(&install_name, current_app) {
                    let _ = db.delete_skill(&skill.id);
                    return Err(err);
                }
                Ok(skill)
            })?;

            log::info!(
                "Skill {} installed from ZIP, enabled for {:?}",
                skill.name,
                current_app
            );
            installed.push(skill);
        }

        // 清理临时目录
        let _ = fs::remove_dir_all(&temp_dir);

        Ok(installed)
    }

    /// 解压本地 ZIP 文件到临时目录（与仓库下载共用同一个安全解压器）
    fn extract_local_zip(zip_path: &Path) -> Result<PathBuf> {
        let file = fs::File::open(zip_path)
            .with_context(|| format!("Failed to open ZIP file: {}", zip_path.display()))?;

        let mut archive = zip::ZipArchive::new(file)
            .with_context(|| format!("Failed to read ZIP file: {}", zip_path.display()))?;

        // 失败时 TempDir 被丢弃并删除；成功后由调用方清理
        let temp_dir = tempfile::Builder::new()
            .prefix(SKILL_DOWNLOAD_TEMP_PREFIX)
            .tempdir()?;

        let mut extracted = skill_archive::extract_zip_safely(
            &mut archive,
            temp_dir.path(),
            false,
            skill_archive::ExtractLimits::default(),
        )?;
        Self::resolve_symlinks_in_dir(temp_dir.path(), &extracted.symlinks, &mut extracted.budget)?;

        Ok(temp_dir.keep())
    }

    /// 递归扫描目录查找包含 SKILL.md 的技能目录
    fn scan_skills_in_dir(dir: &Path) -> Result<Vec<PathBuf>> {
        let mut skill_dirs = Vec::new();
        Self::scan_skills_recursive(dir, &mut skill_dirs)?;
        Ok(skill_dirs)
    }

    /// 递归扫描辅助函数
    fn scan_skills_recursive(current: &Path, results: &mut Vec<PathBuf>) -> Result<()> {
        // 检查当前目录是否包含 SKILL.md
        let skill_md = current.join("SKILL.md");
        if skill_md.exists() {
            results.push(current.to_path_buf());
            // 找到后不再递归子目录（一个 skill 目录）
            return Ok(());
        }

        // 递归子目录
        if let Ok(entries) = fs::read_dir(current) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    // 跳过隐藏目录
                    let dir_name = entry.file_name().to_string_lossy().to_string();
                    if dir_name.starts_with('.') {
                        continue;
                    }
                    Self::scan_skills_recursive(&path, results)?;
                }
            }
        }

        Ok(())
    }

    // ========== 仓库管理（保留原有逻辑）==========

    /// 列出仓库
    pub fn list_repos(&self, store: &SkillStore) -> Vec<SkillRepo> {
        store.repos.clone()
    }

    /// 添加仓库
    pub fn add_repo(&self, store: &mut SkillStore, repo: SkillRepo) -> Result<()> {
        if let Some(pos) = store
            .repos
            .iter()
            .position(|r| r.owner == repo.owner && r.name == repo.name)
        {
            store.repos[pos] = repo;
        } else {
            store.repos.push(repo);
        }

        Ok(())
    }

    /// 删除仓库
    pub fn remove_repo(&self, store: &mut SkillStore, owner: String, name: String) -> Result<()> {
        store
            .repos
            .retain(|r| !(r.owner == owner && r.name == name));

        Ok(())
    }

    // ========== skills.sh 搜索 ==========

    /// 搜索 skills.sh 公共目录
    pub async fn search_skills_sh(
        query: &str,
        limit: usize,
        offset: usize,
    ) -> Result<SkillsShSearchResult> {
        let client = crate::proxy::http_client::get();

        let url = url::Url::parse_with_params(
            "https://skills.sh/api/search",
            &[
                ("q", query),
                ("limit", &limit.to_string()),
                ("offset", &offset.to_string()),
            ],
        )?;

        let resp = client
            .get(url)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json::<SkillsShApiResponse>()
            .await?;

        let skills = resp
            .skills
            .into_iter()
            .filter_map(Self::skills_sh_discoverable)
            .collect();

        Ok(SkillsShSearchResult {
            skills,
            total_count: resp.count,
            query: resp.query,
        })
    }

    /// A skills.sh result whose `source` is a GitHub `owner/repo`; `None` for
    /// other hosts (如 "skills.volces.com"、"mcp-hub.momenta.works").
    fn skills_sh_discoverable(s: SkillsShApiSkill) -> Option<SkillsShDiscoverableSkill> {
        let (owner, repo) = skills_sh_github_repo(&s.source)?;
        Some(SkillsShDiscoverableSkill {
            key: s.id,
            name: s.name,
            directory: s.skill_id,
            readme_url: Some(format!("https://github.com/{owner}/{repo}")),
            repo_owner: owner,
            repo_name: repo,
            repo_branch: "main".to_string(),
            installs: s.installs,
        })
    }
}

/// Split a skills.sh `source` into GitHub owner and repo (CCS-248). Owners are
/// letters, digits and `-`, so a host name ("skills.volces.com/foo") never
/// passes; repo names may also hold `.` and `_`, the same names installs
/// accept, and no further `/`.
fn skills_sh_github_repo(source: &str) -> Option<(String, String)> {
    let (owner, repo) = source.split_once('/')?;
    let owner_ok = !owner.is_empty()
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !owner_ok || skill_archive::validate_repo_segment("name", repo).is_err() {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

// ========== 迁移支持 ==========

/// 从 lock 文件信息构建 skill 的 ID、仓库字段和 readme URL
///
/// 返回 (id, repo_owner, repo_name, repo_branch, readme_url)
fn build_repo_info_from_lock(
    lock: &HashMap<String, LockRepoInfo>,
    dir_name: &str,
) -> (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    match lock.get(dir_name) {
        Some(info) => {
            let branch = info.branch.clone();
            let url_branch = branch.clone().unwrap_or_else(|| "HEAD".to_string());
            // 优先使用 lock 文件中的 skillPath，否则回退到 dir_name/SKILL.md
            let fallback = format!("{dir_name}/SKILL.md");
            let doc_path = info.skill_path.as_deref().unwrap_or(&fallback);
            let url = Some(SkillService::build_skill_doc_url(
                &info.owner,
                &info.repo,
                &url_branch,
                doc_path,
            ));
            (
                format!("{}/{}:{dir_name}", info.owner, info.repo),
                Some(info.owner.clone()),
                Some(info.repo.clone()),
                branch,
                url,
            )
        }
        None => (format!("local:{dir_name}"), None, None, None, None),
    }
}

/// 将 lock 文件中发现的仓库保存到 skill_repos（去重）
fn save_repos_from_lock(
    db: &Arc<Database>,
    lock: &HashMap<String, LockRepoInfo>,
    directories: impl Iterator<Item = impl AsRef<str>>,
) {
    let existing_repos: HashSet<(String, String)> = db
        .get_skill_repos()
        .unwrap_or_default()
        .into_iter()
        .map(|r| (r.owner, r.name))
        .collect();
    let mut added = HashSet::new();

    for dir_name in directories {
        if let Some(info) = lock.get(dir_name.as_ref()) {
            let key = (info.owner.clone(), info.repo.clone());
            if !existing_repos.contains(&key) && added.insert(key) {
                let skill_repo = SkillRepo {
                    owner: info.owner.clone(),
                    name: info.repo.clone(),
                    // 未知分支时使用 HEAD 语义，后续下载会回退到 main/master。
                    branch: info.branch.clone().unwrap_or_else(|| "HEAD".to_string()),
                    enabled: true,
                };
                if let Err(e) = db.save_skill_repo(&skill_repo) {
                    log::warn!("保存 skill 仓库 {}/{} 失败: {}", info.owner, info.repo, e);
                } else {
                    log::info!(
                        "从 agents lock 文件发现并添加仓库: {}/{} ({})",
                        info.owner,
                        info.repo,
                        skill_repo.branch
                    );
                }
            }
        }
    }
}

/// 首次启动迁移：扫描应用目录，重建数据库
pub fn migrate_skills_to_ssot(db: &Arc<Database>) -> Result<usize> {
    let _lock = SkillService::lock_mutations();
    let ssot_dir = SkillService::get_ssot_dir()?;
    let agents_lock = parse_agents_lock();
    let snapshot: Vec<LegacySkillMigrationRow> =
        match db.get_setting("skills_ssot_migration_snapshot")? {
            Some(value) if !value.trim().is_empty() => match serde_json::from_str(&value) {
                Ok(rows) => rows,
                Err(err) => {
                    log::warn!("解析 skills 迁移快照失败，将回退到文件系统扫描: {err}");
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };

    let has_snapshot = !snapshot.is_empty();
    let mut discovered: HashMap<String, SkillApps> = HashMap::new();

    if has_snapshot {
        for row in &snapshot {
            if let Ok(app) = row.app_type.parse::<AppType>() {
                discovered
                    .entry(row.directory.clone())
                    .or_default()
                    .set_enabled_for(&app, true);
            }
        }
    }

    // 扫描各应用目录
    for app in AppType::all() {
        let app_dir = match SkillService::get_app_skills_dir(&app) {
            Ok(d) => d,
            Err(_) => continue,
        };

        let entries = match fs::read_dir(&app_dir) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let dir_name = entry.file_name().to_string_lossy().to_string();
            if dir_name.starts_with('.') {
                continue;
            }
            if !path.join("SKILL.md").exists() {
                continue;
            }
            if has_snapshot && !discovered.contains_key(&dir_name) {
                continue;
            }

            // 复制到 SSOT（如果不存在）
            let ssot_path = ssot_dir.join(&dir_name);
            if !ssot_path.exists() {
                ssot::replace(&path, &ssot_path)?;
            }

            if !has_snapshot {
                discovered
                    .entry(dir_name)
                    .or_default()
                    .set_enabled_for(&app, true);
            }
        }
    }

    // 重建数据库
    db.clear_skills()?;

    // 将 lock 文件中发现的仓库保存到 skill_repos
    save_repos_from_lock(db, &agents_lock, discovered.keys());

    let mut count = 0;
    for (directory, apps) in discovered {
        let ssot_path = ssot_dir.join(&directory);
        let skill_md = ssot_path.join("SKILL.md");

        let (name, description) = SkillService::read_skill_name_desc(&skill_md, &directory);

        let (id, repo_owner, repo_name, repo_branch, readme_url) =
            build_repo_info_from_lock(&agents_lock, &directory);

        let content_hash = SkillService::compute_dir_hash(&ssot_path).ok();

        let skill = InstalledSkill {
            id,
            name,
            description,
            directory,
            repo_owner,
            repo_name,
            repo_branch,
            readme_url,
            apps,
            installed_at: chrono::Utc::now().timestamp(),
            content_hash,
            updated_at: 0,
        };

        db.save_skill(&skill)?;
        count += 1;
    }

    let _ = db.set_setting("skills_ssot_migration_snapshot", "");

    log::info!("Skills 迁移完成，共 {count} 个");

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn skills_sh_result(source: &str) -> SkillsShApiSkill {
        SkillsShApiSkill {
            id: format!("{source}/web"),
            skill_id: "web".to_string(),
            name: "web".to_string(),
            installs: 7,
            source: source.to_string(),
        }
    }

    #[test]
    fn skills_sh_search_keeps_github_repos_with_a_dot_in_the_name() {
        let skill = SkillService::skills_sh_discoverable(skills_sh_result("owner/next.js"))
            .expect("a dot in the repo name is kept");
        assert_eq!(skill.repo_owner, "owner");
        assert_eq!(skill.repo_name, "next.js");
        assert_eq!(
            skill.readme_url.as_deref(),
            Some("https://github.com/owner/next.js")
        );
        assert!(
            SkillService::skills_sh_discoverable(skills_sh_result("my-org/agent_skills")).is_some()
        );

        for source in [
            "skills.volces.com/foo",
            "mcp-hub.momenta.works/bar",
            "owner/repo/extra",
            "owner",
            "/repo",
            "owner/",
            "owner/..",
            "own_er/repo",
        ] {
            assert!(
                SkillService::skills_sh_discoverable(skills_sh_result(source)).is_none(),
                "{source}"
            );
        }
    }

    fn write_skill(dir: &Path, name: &str) {
        fs::create_dir_all(dir).expect("create skill dir");
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Test skill\n---\n"),
        )
        .expect("write SKILL.md");
    }

    #[test]
    #[serial_test::serial]
    fn get_app_skills_dir_honors_test_home_override() {
        // 回归：曾直呼 dirs::home_dir() 绕过 CC_SWITCH_TEST_HOME——Unix 上碰巧跟 $HOME
        // 一致所以测试能过，Windows 上 dirs 走 Known Folder API，测试隔离整体失效
        // （tests/skill_sync.rs 扫到 runner 真实用户目录）。
        let temp = crate::test_support::TestHome::new();

        let dir =
            SkillService::get_app_skills_dir(&AppType::Claude).expect("resolve claude skills dir");
        assert!(
            dir.starts_with(temp.path()),
            "skills dir must live under the overridden test home, got {}",
            dir.display()
        );
    }

    fn installed_skill(id: &str, name: &str) -> InstalledSkill {
        InstalledSkill {
            id: id.to_string(),
            name: name.to_string(),
            description: None,
            directory: name.to_string(),
            repo_owner: Some("owner".to_string()),
            repo_name: Some("repo".to_string()),
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        }
    }

    #[test]
    fn repo_check_failures_reports_every_skill_in_the_failed_repo() {
        // 回归（CCS-081）：仓库下载失败曾被静默跳过，前端据空结果提示"全部最新"。
        let skills = vec![
            installed_skill("owner/repo:a", "a"),
            installed_skill("owner/repo:b", "b"),
        ];
        let failed = repo_check_failures("owner", "repo", &skills, "network down");
        assert_eq!(failed.len(), 2);
        assert_eq!(failed[0].skill_id, "owner/repo:a");
        assert_eq!(failed[1].name, "b");
        assert!(failed
            .iter()
            .all(|f| f.repo == "owner/repo" && f.error == "network down"));
    }

    #[test]
    fn skill_update_check_result_serializes_updates_and_failed() {
        let result = SkillUpdateCheckResult {
            updates: vec![],
            failed: repo_check_failures(
                "owner",
                "repo",
                &[installed_skill("owner/repo:a", "a")],
                "timeout",
            ),
        };
        let json = serde_json::to_value(&result).expect("serialize");
        assert_eq!(json["updates"], serde_json::json!([]));
        assert_eq!(json["failed"][0]["skillId"], "owner/repo:a");
        assert_eq!(json["failed"][0]["repo"], "owner/repo");
        assert_eq!(json["failed"][0]["error"], "timeout");
    }

    #[test]
    fn resolve_skill_source_dir_returns_repo_root_for_root_level_skill() {
        let temp = tempdir().expect("tempdir");
        write_skill(temp.path(), "Root Skill");

        let resolved = SkillService::resolve_skill_source_dir(temp.path(), "last30days-skill-cn")
            .expect("root-level skill should resolve to the extracted repo root");

        assert_eq!(resolved, temp.path());
    }

    #[test]
    fn resolve_skill_source_dir_returns_direct_nested_directory_when_present() {
        let temp = tempdir().expect("tempdir");
        let nested = temp.path().join("skills").join("nested-skill");
        write_skill(&nested, "Nested Skill");

        let resolved = SkillService::resolve_skill_source_dir(temp.path(), "skills/nested-skill")
            .expect("nested skill should resolve from its relative source path");

        assert_eq!(resolved, nested);
    }

    #[test]
    fn resolve_skill_source_dir_falls_back_to_matching_install_name() {
        let temp = tempdir().expect("tempdir");
        let nested = temp.path().join("skills").join("nested-skill");
        write_skill(&nested, "Nested Skill");

        let resolved = SkillService::resolve_skill_source_dir(temp.path(), "nested-skill")
            .expect("install name should fall back to the matching discovered skill directory");

        assert_eq!(resolved, nested);
    }

    #[test]
    fn replace_dest_with_copy_rejects_empty_source_without_touching_existing_dest() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source-skill");
        let dest = temp.path().join("app-skills").join("source-skill");
        fs::create_dir_all(&source).expect("create empty source");
        write_skill(&dest, "Existing Skill");

        let err = SkillService::replace_dest_with_copy(&source, &dest, "source-skill")
            .expect_err("empty source should not replace existing app skill");

        assert!(
            err.to_string().contains("SKILL.md"),
            "unexpected error: {err:#}"
        );
        assert!(
            dest.join("SKILL.md").is_file(),
            "existing destination skill should be preserved"
        );
    }

    // ===== CCS-010: 下载 / 解压安全 =====

    /// 本地一次性 HTTP 服务：对每个连接返回 `responses` 中的下一个响应（None 表示挂起不回）。
    fn spawn_http_server(responses: Vec<Option<String>>) -> url::Url {
        spawn_http_server_bytes(
            responses
                .into_iter()
                .map(|r| r.map(String::into_bytes))
                .collect(),
        )
    }

    fn spawn_http_server_bytes(responses: Vec<Option<Vec<u8>>>) -> url::Url {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                match response {
                    Some(body) => {
                        let _ = stream.write_all(&body);
                    }
                    None => {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                    }
                }
            }
        });
        url::Url::parse(&format!("http://{addr}/")).unwrap()
    }

    fn count_skill_temp_dirs() -> usize {
        fs::read_dir(std::env::temp_dir())
            .map(|rd| {
                rd.flatten()
                    .filter(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .starts_with(SKILL_DOWNLOAD_TEMP_PREFIX)
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    fn loopback_no_proxy() -> crate::test_support::EnvVarGuard {
        let mut env = crate::test_support::EnvVarGuard::new();
        env.set("NO_PROXY", "127.0.0.1,localhost")
            .set("no_proxy", "127.0.0.1,localhost");
        env
    }

    fn test_repo(branch: &str) -> SkillRepo {
        SkillRepo {
            owner: "owner".to_string(),
            name: "repo".to_string(),
            branch: branch.to_string(),
            enabled: true,
        }
    }

    const NOT_FOUND: &str =
        "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";

    #[tokio::test]
    #[serial_test::serial]
    async fn failed_downloads_and_branch_fallbacks_leave_no_temp_dirs() {
        let _env = loopback_no_proxy();
        let before = count_skill_temp_dirs();
        // dev -> main -> master 三次尝试全部 404
        let base = spawn_http_server(vec![
            Some(NOT_FOUND.to_string()),
            Some(NOT_FOUND.to_string()),
            Some(NOT_FOUND.to_string()),
        ]);
        let err = SkillService::new()
            .download_repo_from(&base, &test_repo("dev"))
            .await
            .expect_err("all branches 404");
        assert!(err.to_string().contains("DOWNLOAD_FAILED"), "{err}");
        assert_eq!(count_skill_temp_dirs(), before);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn timed_out_download_leaves_no_temp_dirs() {
        let _env = loopback_no_proxy();
        let before = count_skill_temp_dirs();
        let base = spawn_http_server(vec![None]);
        let service = SkillService::new();
        let result = tokio::time::timeout(
            std::time::Duration::from_millis(300),
            service.download_repo_from(&base, &test_repo("main")),
        )
        .await;
        assert!(result.is_err(), "download should time out");
        assert_eq!(count_skill_temp_dirs(), before);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn oversized_download_is_rejected_and_cleaned_up() {
        let _env = loopback_no_proxy();
        let before = count_skill_temp_dirs();
        let too_big = skill_archive::MAX_SKILL_ARCHIVE_DOWNLOAD_BYTES + 1;
        let response =
            format!("HTTP/1.1 200 OK\r\ncontent-length: {too_big}\r\nconnection: close\r\n\r\n");
        let base = spawn_http_server(vec![
            Some(response.clone()),
            Some(response.clone()),
            Some(response),
        ]);
        let err = SkillService::new()
            .download_repo_from(&base, &test_repo("main"))
            .await
            .expect_err("oversized download");
        assert!(err.to_string().contains("DOWNLOAD_TOO_LARGE"), "{err}");
        assert_eq!(count_skill_temp_dirs(), before);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn redirects_to_foreign_hosts_are_refused() {
        let _env = loopback_no_proxy();
        let redirect = "HTTP/1.1 302 Found\r\nlocation: https://evil.example.com/payload.zip\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string();
        let base = spawn_http_server(vec![
            Some(redirect.clone()),
            Some(redirect.clone()),
            Some(redirect),
        ]);
        let err = SkillService::new()
            .download_repo_from(&base, &test_repo("main"))
            .await
            .expect_err("redirect must be refused");
        assert!(
            format!("{err:#}").contains("disallowed host"),
            "unexpected error: {err:#}"
        );
    }

    fn write_skill_dir(dir: &Path, body: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), "---\nname: demo\n---\n").unwrap();
        fs::write(dir.join("prompt.md"), body).unwrap();
    }

    #[test]
    #[serial_test::serial]
    fn materialize_into_ssot_adopts_identical_and_backs_up_different_content() {
        let _home = crate::test_support::TestHome::new();
        let temp = tempdir().unwrap();
        let source = temp.path().join("download").join("demo");
        let dest = temp.path().join("ssot").join("demo");
        write_skill_dir(&source, "repo content");

        // Missing destination: plain copy.
        SkillService::materialize_into_ssot(&source, &dest, "demo", || Ok(())).unwrap();
        assert_eq!(
            fs::read_to_string(dest.join("prompt.md")).unwrap(),
            "repo content"
        );

        // Identical content: adopted, no backup.
        SkillService::materialize_into_ssot(&source, &dest, "demo", || Ok(())).unwrap();
        assert!(SkillService::list_backups().unwrap().is_empty());

        // Same path (import from the SSOT itself): untouched.
        SkillService::materialize_into_ssot(&dest, &dest, "demo", || Ok(())).unwrap();
        assert!(dest.join("prompt.md").exists());

        // Different, unverified content is never kept as the repo's copy:
        // it is backed up, then replaced by the downloaded content.
        fs::write(dest.join("prompt.md"), "foreign content").unwrap();
        SkillService::materialize_into_ssot(&source, &dest, "demo", || Ok(())).unwrap();
        assert_eq!(
            fs::read_to_string(dest.join("prompt.md")).unwrap(),
            "repo content"
        );
        let backups = SkillService::list_backups().unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            fs::read_to_string(Path::new(&backups[0].backup_path).join("skill/prompt.md")).unwrap(),
            "foreign content"
        );
    }

    fn budget(max_entries: usize, max_total_bytes: u64) -> skill_archive::ExtractBudget {
        skill_archive::ExtractBudget::new(skill_archive::ExtractLimits {
            max_entries,
            max_total_bytes,
        })
    }

    #[test]
    fn resolve_symlinks_skips_links_to_self_or_ancestors() {
        let temp = tempdir().unwrap();
        let base = temp.path();
        write_skill(&base.join("skill"), "s");
        let links = vec![
            (base.join("skill").join("up"), "..".to_string()),
            (base.join("skill").join("self"), ".".to_string()),
            (
                base.join("skill").join("nested").join("root"),
                "../..".to_string(),
            ),
        ];
        SkillService::resolve_symlinks_in_dir(base, &links, &mut budget(1_000, 1 << 20))
            .expect("ancestor links are skipped, not followed");
        assert!(!base.join("skill/up").exists());
        assert!(!base.join("skill/self").exists());
        assert!(!base.join("skill/nested/root").exists());
    }

    #[test]
    fn resolve_symlinks_copies_sibling_directories() {
        let temp = tempdir().unwrap();
        let base = temp.path();
        write_skill(&base.join("shared"), "shared");
        fs::create_dir_all(base.join("skill")).unwrap();
        let links = vec![(base.join("skill").join("shared"), "../shared".to_string())];
        SkillService::resolve_symlinks_in_dir(base, &links, &mut budget(1_000, 1 << 20)).unwrap();
        assert!(base.join("skill/shared/SKILL.md").is_file());
    }

    #[test]
    fn resolve_symlinks_counts_copies_against_extract_limits() {
        let temp = tempdir().unwrap();
        let base = temp.path();
        fs::create_dir_all(base.join("data")).unwrap();
        fs::write(base.join("data/big.bin"), vec![b'x'; 4096]).unwrap();
        let links: Vec<(PathBuf, String)> = (0..4)
            .map(|i| (base.join(format!("copy{i}")), "data".to_string()))
            .collect();

        let err = SkillService::resolve_symlinks_in_dir(base, &links, &mut budget(1_000, 10_000))
            .expect_err("copied bytes must count against the byte limit");
        assert!(err.to_string().contains("ARCHIVE_TOO_LARGE"), "{err}");

        let file_links = vec![
            (base.join("f1"), "data/big.bin".to_string()),
            (base.join("f2"), "data/big.bin".to_string()),
        ];
        let err = SkillService::resolve_symlinks_in_dir(base, &file_links, &mut budget(1, 1 << 20))
            .expect_err("copied entries must count against the entry limit");
        assert!(
            err.to_string().contains("ARCHIVE_TOO_MANY_ENTRIES"),
            "{err}"
        );
    }

    #[test]
    #[serial_test::serial]
    fn local_zip_with_ancestor_directory_symlink_extracts() {
        use std::io::Write;
        let temp = tempdir().unwrap();
        let zip_path = temp.path().join("loop.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            writer.start_file("skill/SKILL.md", opts).unwrap();
            writer.write_all(b"---\nname: s\n---\n").unwrap();
            writer.add_symlink("skill/loop", "..", opts).unwrap();
            writer.finish().unwrap();
        }
        let dir = SkillService::extract_local_zip(&zip_path).expect("extract");
        let _cleanup = RemoveDirOnDrop(dir.clone());
        assert!(dir.join("skill/SKILL.md").is_file());
        assert!(!dir.join("skill/loop").exists());
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;
        let file = fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        for (name, data) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    #[serial_test::serial]
    fn local_zip_rejects_traversal_entries_and_cleans_up() {
        let temp = tempdir().unwrap();
        let zip_path = temp.path().join("evil.zip");
        write_zip(
            &zip_path,
            &[
                ("root/SKILL.md", b"---\nname: x\n---\n"),
                ("root/../x", b"pwned"),
            ],
        );
        let before = count_skill_temp_dirs();
        let err = SkillService::extract_local_zip(&zip_path).expect_err("must reject");
        assert!(err.to_string().contains("UNSAFE_ARCHIVE_ENTRY"), "{err}");
        assert_eq!(count_skill_temp_dirs(), before);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn github_path_rejects_traversal_entries_via_shared_extractor() {
        let _env = loopback_no_proxy();
        let temp = tempdir().unwrap();
        let zip_path = temp.path().join("evil.zip");
        write_zip(
            &zip_path,
            &[("root/SKILL.md", b"ok"), ("root/../x", b"pwned")],
        );
        let body = fs::read(&zip_path).unwrap();
        let mut response = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(&body);

        let before = count_skill_temp_dirs();
        let base = spawn_http_server_bytes(vec![
            Some(response.clone()),
            Some(response.clone()),
            Some(response),
        ]);
        let err = SkillService::new()
            .download_repo_from(&base, &test_repo("main"))
            .await
            .expect_err("must reject crafted archive");
        assert!(err.to_string().contains("UNSAFE_ARCHIVE_ENTRY"), "{err}");
        assert_eq!(count_skill_temp_dirs(), before);
    }

    /// Golden cases for SKILL.md front matter. The expected values were
    /// produced with serde_yaml 0.9.34, before the move to serde_norway
    /// (CCS-296); a YAML crate change must not alter any of them.
    #[test]
    fn skill_md_front_matter_matches_golden_cases() {
        let crlf = |s: &str| s.replace('\n', "\r\n");
        let cases: Vec<(&str, String, Option<&str>, Option<&str>)> = vec![
            (
                "plain",
                "---\nname: pdf-tools\ndescription: Extract text from PDFs.\n---\n# PDF\n".into(),
                Some("pdf-tools"),
                Some("Extract text from PDFs."),
            ),
            (
                "quoted and escaped",
                "---\nname: \"quoted: name\"\ndescription: 'It''s \"here\"'\n---\n".into(),
                Some("quoted: name"),
                Some("It's \"here\""),
            ),
            (
                "folded block",
                "---\nname: folded\ndescription: >\n  First line\n  same paragraph\n\n  Second paragraph\n---\n".into(),
                Some("folded"),
                Some("First line same paragraph\nSecond paragraph"),
            ),
            (
                "literal block, stripped",
                "---\nname: literal\ndescription: |-\n  Line A\n    indented B\n---\n".into(),
                Some("literal"),
                Some("Line A\n  indented B"),
            ),
            (
                "BOM, CRLF and unicode",
                format!("\u{feff}{}", crlf("---\nname: 中文技能\ndescription: 处理 PDF 文件 😀\n---\nbody\n")),
                Some("中文技能"),
                Some("处理 PDF 文件 😀"),
            ),
            (
                "unknown keys are ignored",
                "---\nname: extra\nlicense: MIT\nallowed-tools: [Read, Write]\nmetadata:\n  version: 1.0\ndescription: kept\n---\n".into(),
                Some("extra"),
                Some("kept"),
            ),
            (
                "comments and anchors",
                "---\nname: &n anchored # trailing comment\n# a comment line\ndescription: *n\n---\n".into(),
                Some("anchored"),
                Some("anchored"),
            ),
            (
                "boolean-like and numeric scalars",
                "---\nname: yes\ndescription: 1.50\n---\n".into(),
                Some("yes"),
                Some("1.50"),
            ),
            (
                "empty and missing values",
                "---\nname: \"\"\ndescription:\n---\n".into(),
                Some(""),
                None,
            ),
            (
                "invalid YAML falls back to nothing",
                "---\nname: [unclosed\ndescription: lost\n---\n".into(),
                None,
                None,
            ),
            (
                "no front matter",
                "# Just a heading\n".into(),
                None,
                None,
            ),
        ];

        let dir = tempdir().unwrap();
        let mut mismatches = Vec::new();
        for (label, content, name, description) in cases {
            let path = dir.path().join("SKILL.md");
            fs::write(&path, content).unwrap();
            let meta = SkillService::parse_skill_metadata_static(&path).unwrap();
            let got = (meta.name.as_deref(), meta.description.as_deref());
            if got != (name, description) {
                mismatches.push(format!(
                    "{label}: got {got:?}, want {:?}",
                    (name, description)
                ));
            }
        }
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }
}

/// CCS-141 / CCS-147: staged SSOT writes, best-effort sync, two-phase migration.
#[cfg(test)]
mod staged_write_tests {
    use super::*;

    pub(super) fn write_skill_md(dir: &Path, body: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {body}\ndescription: d\n---\n{body}\n"),
        )
        .unwrap();
        fs::write(dir.join("extra.txt"), body).unwrap();
    }

    pub(super) fn skill_row(dir: &str) -> InstalledSkill {
        InstalledSkill {
            id: format!("owner/repo:{dir}"),
            name: dir.to_string(),
            description: None,
            directory: dir.to_string(),
            repo_owner: Some("owner".into()),
            repo_name: Some("repo".into()),
            repo_branch: Some("main".into()),
            readme_url: None,
            apps: SkillApps::only(&AppType::Claude),
            installed_at: 1,
            content_hash: Some("old-hash".into()),
            updated_at: 0,
        }
    }

    fn fail_skill_writes(db: &Database, id: &str) {
        db.conn
            .lock()
            .unwrap()
            .execute_batch(&format!(
                "CREATE TRIGGER fail_skill BEFORE INSERT ON skills WHEN NEW.id = '{id}'
                 BEGIN SELECT RAISE(ABORT, 'injected'); END;"
            ))
            .unwrap();
    }

    fn allow_skill_writes(db: &Database) {
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_skill;")
            .unwrap();
    }

    pub(super) fn setup() -> (crate::test_support::TestHome, Arc<Database>) {
        let home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        (home, Arc::new(Database::memory().unwrap()))
    }

    fn visible_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .map(|it| {
                it.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    #[serial_test::serial]
    fn update_copy_failure_keeps_previous_dir_and_row() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("upd-copy"), "old");
        let row = skill_row("upd-copy");
        db.save_skill(&row).unwrap();

        let tmp = tempfile::tempdir().unwrap();
        write_skill_md(tmp.path(), "new");
        ssot::fault::fail_next_copy_of("upd-copy");
        let err = SkillService::apply_update(&db, &ssot, &row, tmp.path(), "o", "r", "main".into());
        ssot::fault::clear();

        assert!(err.is_err());
        assert_eq!(
            fs::read_to_string(ssot.join("upd-copy/extra.txt")).unwrap(),
            "old"
        );
        assert_eq!(visible_entries(&ssot), vec!["upd-copy".to_string()]);
        let stored = db.get_installed_skill(&row.id).unwrap().unwrap();
        assert_eq!(stored.content_hash.as_deref(), Some("old-hash"));
    }

    #[test]
    #[serial_test::serial]
    fn update_aborts_without_deleting_when_backup_fails() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("upd-bak"), "old");
        let row = skill_row("upd-bak");
        db.save_skill(&row).unwrap();
        // A file where the backup directory should be makes the backup fail.
        let backups = get_app_config_dir().join("skill-backups");
        let _ = fs::remove_dir_all(&backups);
        fs::write(&backups, "not a dir").unwrap();

        let tmp = tempfile::tempdir().unwrap();
        write_skill_md(tmp.path(), "new");
        let err = SkillService::apply_update(&db, &ssot, &row, tmp.path(), "o", "r", "main".into())
            .expect_err("backup failure must abort the update");
        assert!(format!("{err:#}").contains("back up"), "{err:#}");
        assert_eq!(
            fs::read_to_string(ssot.join("upd-bak/extra.txt")).unwrap(),
            "old"
        );
        assert_eq!(visible_entries(&ssot), vec!["upd-bak".to_string()]);
        let stored = db.get_installed_skill(&row.id).unwrap().unwrap();
        assert_eq!(stored.content_hash.as_deref(), Some("old-hash"));
    }

    #[test]
    #[serial_test::serial]
    fn update_db_failure_restores_previous_dir() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("upd-db"), "old");
        let row = skill_row("upd-db");
        db.save_skill(&row).unwrap();
        fail_skill_writes(&db, &row.id);

        let tmp = tempfile::tempdir().unwrap();
        write_skill_md(tmp.path(), "new");
        assert!(
            SkillService::apply_update(&db, &ssot, &row, tmp.path(), "o", "r", "main".into())
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(ssot.join("upd-db/extra.txt")).unwrap(),
            "old"
        );
        assert_eq!(visible_entries(&ssot), vec!["upd-db".to_string()]);
    }

    fn discoverable(dir: &str) -> DiscoverableSkill {
        DiscoverableSkill {
            key: format!("owner/repo:{dir}"),
            name: dir.to_string(),
            description: String::new(),
            directory: dir.to_string(),
            readme_url: None,
            repo_owner: "owner".into(),
            repo_name: "repo".into(),
            repo_branch: "main".into(),
        }
    }

    #[test]
    #[serial_test::serial]
    fn failed_install_leaves_nothing_and_retry_uses_fresh_content() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        let skill = discoverable("inst");
        fail_skill_writes(&db, &skill.key);

        let download = tempfile::tempdir().unwrap().keep();
        write_skill_md(&download.join("inst"), "first");
        let dest = ssot.join("inst");
        let err = SkillService::finish_install(
            &db,
            &skill,
            &AppType::Claude,
            download.clone(),
            "main".into(),
            Path::new("inst"),
            "inst",
            &dest,
        );
        assert!(err.is_err());
        assert!(
            visible_entries(&ssot).is_empty(),
            "{:?}",
            visible_entries(&ssot)
        );
        assert!(!download.exists(), "download temp dir is removed");

        allow_skill_writes(&db);
        let download = tempfile::tempdir().unwrap().keep();
        write_skill_md(&download.join("inst"), "second");
        SkillService::finish_install(
            &db,
            &skill,
            &AppType::Claude,
            download,
            "main".into(),
            Path::new("inst"),
            "inst",
            &dest,
        )
        .expect("retry installs");
        assert_eq!(
            fs::read_to_string(dest.join("extra.txt")).unwrap(),
            "second"
        );
    }

    #[test]
    #[serial_test::serial]
    fn failed_restore_leaves_no_partial_target() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        let src = tempfile::tempdir().unwrap();
        write_skill_md(src.path(), "backup");
        let row = skill_row("rest");
        let backup =
            SkillService::create_skill_backup(src.path(), &row, SkillBackupKind::Uninstall)
                .unwrap();
        let backup_id = backup.file_name().unwrap().to_string_lossy().to_string();
        fail_skill_writes(&db, &row.id);

        assert!(SkillService::restore_from_backup(&db, &backup_id, &AppType::Claude).is_err());
        assert!(
            visible_entries(&ssot).is_empty(),
            "{:?}",
            visible_entries(&ssot)
        );

        allow_skill_writes(&db);
        SkillService::restore_from_backup(&db, &backup_id, &AppType::Claude)
            .expect("restore can be retried");
        assert_eq!(
            fs::read_to_string(ssot.join("rest/extra.txt")).unwrap(),
            "backup"
        );
    }

    #[test]
    #[serial_test::serial]
    fn sync_to_app_links_every_other_skill_and_names_the_missing_one() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        for name in ["a-ok", "c-ok"] {
            write_skill_md(&ssot.join(name), name);
        }
        for name in ["a-ok", "b-missing", "c-ok"] {
            db.save_skill(&skill_row(name)).unwrap();
        }

        let err = SkillService::sync_to_app(&db, &AppType::Claude)
            .expect_err("missing skill is reported");
        assert!(format!("{err:#}").contains("b-missing"), "{err:#}");
        let app_dir = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();
        assert!(app_dir.join("a-ok/SKILL.md").exists());
        assert!(
            app_dir.join("c-ok/SKILL.md").exists(),
            "skills after the failure are linked"
        );
    }

    fn migration_fixture(db: &Database, names: &[&str]) -> PathBuf {
        let old = SkillService::get_ssot_dir().unwrap();
        for name in names {
            write_skill_md(&old.join(name), name);
            db.save_skill(&skill_row(name)).unwrap();
        }
        old
    }

    #[test]
    #[serial_test::serial]
    fn migration_copy_failure_changes_nothing() {
        let (_home, db) = setup();
        let old = migration_fixture(&db, &["m-a", "m-b", "m-c"]);
        let new = SkillService::ssot_dir_for(SkillStorageLocation::Unified);

        ssot::fault::fail_next_copy_of("m-b");
        let err = SkillService::migrate_storage(&db, SkillStorageLocation::Unified);
        ssot::fault::clear();

        assert!(err.is_err());
        assert_eq!(
            crate::settings::get_skill_storage_location(),
            SkillStorageLocation::CcSwitch
        );
        for name in ["m-a", "m-b", "m-c"] {
            assert_eq!(
                fs::read_to_string(old.join(name).join("extra.txt")).unwrap(),
                name
            );
        }
        assert!(
            visible_entries(&new).is_empty(),
            "{:?}",
            visible_entries(&new)
        );
        assert!(db
            .get_setting(STORAGE_MIGRATION_MARKER_KEY)
            .unwrap()
            .is_none());
    }

    #[test]
    #[serial_test::serial]
    fn migration_reports_conflicting_destination_and_does_not_adopt_it() {
        let (_home, db) = setup();
        let old = migration_fixture(&db, &["m-x"]);
        let new = SkillService::ssot_dir_for(SkillStorageLocation::Unified);
        write_skill_md(&new.join("m-x"), "someone else's");

        let err = SkillService::migrate_storage(&db, SkillStorageLocation::Unified)
            .expect_err("conflict aborts");
        assert!(format!("{err:#}").contains("conflict"), "{err:#}");
        assert_eq!(
            fs::read_to_string(new.join("m-x/extra.txt")).unwrap(),
            "someone else's"
        );
        assert!(old.join("m-x/SKILL.md").exists());
        assert_eq!(
            crate::settings::get_skill_storage_location(),
            SkillStorageLocation::CcSwitch
        );
    }

    #[test]
    #[serial_test::serial]
    fn migration_succeeds_and_relinks() {
        let (_home, db) = setup();
        let old = migration_fixture(&db, &["m-1", "m-2"]);
        let new = SkillService::ssot_dir_for(SkillStorageLocation::Unified);

        let result = SkillService::migrate_storage(&db, SkillStorageLocation::Unified).unwrap();
        assert_eq!(result.migrated_count, 2);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(
            crate::settings::get_skill_storage_location(),
            SkillStorageLocation::Unified
        );
        assert!(!old.join("m-1").exists());
        assert_eq!(
            fs::read_to_string(new.join("m-2/extra.txt")).unwrap(),
            "m-2"
        );
        let app_dir = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();
        assert!(app_dir.join("m-1/SKILL.md").exists());
        assert!(db
            .get_setting(STORAGE_MIGRATION_MARKER_KEY)
            .unwrap()
            .is_none());
    }

    /// Review fix: when both roots resolve to the same directory (symlink),
    /// migration must only switch the setting and never delete a skill.
    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn migration_between_symlinked_roots_keeps_the_only_copy() {
        let (_home, db) = setup();
        let old = migration_fixture(&db, &["same-1"]);
        let new = SkillService::ssot_dir_for(SkillStorageLocation::Unified);
        fs::create_dir_all(new.parent().unwrap()).unwrap();
        let _ = fs::remove_dir_all(&new);
        std::os::unix::fs::symlink(&old, &new).unwrap();

        let result = SkillService::migrate_storage(&db, SkillStorageLocation::Unified).unwrap();
        assert_eq!(result.migrated_count, 0);
        assert_eq!(
            crate::settings::get_skill_storage_location(),
            SkillStorageLocation::Unified
        );
        assert_eq!(
            fs::read_to_string(old.join("same-1/extra.txt")).unwrap(),
            "same-1"
        );

        // A leftover marker pointing at the same directory must not delete it either.
        let marker = StorageMigrationMarker {
            from: SkillStorageLocation::CcSwitch,
            to: SkillStorageLocation::Unified,
            created: vec![],
            moved: vec!["same-1".into()],
        };
        SkillService::write_migration_marker(&db, &marker).unwrap();
        SkillService::recover_interrupted_storage_migration(&db).unwrap();
        assert!(old.join("same-1/SKILL.md").exists());
    }

    /// Crash after the copies were committed but before the setting switched.
    #[test]
    #[serial_test::serial]
    fn crash_before_switch_is_rolled_back() {
        let (_home, db) = setup();
        let old = migration_fixture(&db, &["r-1"]);
        let new = SkillService::ssot_dir_for(SkillStorageLocation::Unified);
        ssot::replace(&old.join("r-1"), &new.join("r-1")).unwrap();
        fs::create_dir_all(ssot::staging_path(&new, "r-2")).unwrap();
        let marker = StorageMigrationMarker {
            from: SkillStorageLocation::CcSwitch,
            to: SkillStorageLocation::Unified,
            created: vec!["r-1".into()],
            moved: vec!["r-1".into()],
        };
        SkillService::write_migration_marker(&db, &marker).unwrap();

        assert!(SkillService::recover_interrupted_storage_migration(&db).unwrap());
        assert!(
            visible_entries(&new).is_empty(),
            "{:?}",
            visible_entries(&new)
        );
        assert!(old.join("r-1/SKILL.md").exists());
        assert_eq!(
            crate::settings::get_skill_storage_location(),
            SkillStorageLocation::CcSwitch
        );
        assert!(db
            .get_setting(STORAGE_MIGRATION_MARKER_KEY)
            .unwrap()
            .is_none());
    }

    /// Crash after the setting switched but before cleanup and relinking.
    #[test]
    #[serial_test::serial]
    fn crash_after_switch_is_finished() {
        let (_home, db) = setup();
        let old = migration_fixture(&db, &["f-1"]);
        let new = SkillService::ssot_dir_for(SkillStorageLocation::Unified);
        ssot::replace(&old.join("f-1"), &new.join("f-1")).unwrap();
        let marker = StorageMigrationMarker {
            from: SkillStorageLocation::CcSwitch,
            to: SkillStorageLocation::Unified,
            created: vec!["f-1".into()],
            moved: vec!["f-1".into()],
        };
        SkillService::write_migration_marker(&db, &marker).unwrap();
        crate::settings::set_skill_storage_location(SkillStorageLocation::Unified).unwrap();

        assert!(SkillService::recover_interrupted_storage_migration(&db).unwrap());
        assert!(!old.join("f-1").exists());
        assert!(new.join("f-1/SKILL.md").exists());
        let app_dir = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();
        assert!(app_dir.join("f-1/SKILL.md").exists());
        assert!(db
            .get_setting(STORAGE_MIGRATION_MARKER_KEY)
            .unwrap()
            .is_none());
    }
}

/// CCS-230: one lock serializes every skill mutation.
#[cfg(test)]
mod mutation_lock_tests {
    use super::staged_write_tests::{setup, skill_row, write_skill_md};
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn app_link(app: &AppType, directory: &str) -> PathBuf {
        SkillService::get_app_skills_dir(app)
            .unwrap()
            .join(directory)
    }

    fn repo() -> SkillRepo {
        SkillRepo {
            owner: "owner".into(),
            name: "repo".into(),
            branch: "main".into(),
            enabled: true,
        }
    }

    fn discoverable(dir: &str) -> DiscoverableSkill {
        DiscoverableSkill {
            key: format!("owner/repo:{dir}"),
            name: dir.to_string(),
            description: String::new(),
            directory: dir.to_string(),
            readme_url: None,
            repo_owner: "owner".into(),
            repo_name: "repo".into(),
            repo_branch: "main".into(),
        }
    }

    /// A downloaded repository holding one skill directory.
    fn download_with(dir: &str, body: &str) -> PathBuf {
        let download = tempfile::tempdir().unwrap().keep();
        write_skill_md(&download.join(dir), body);
        download
    }

    #[test]
    #[serial_test::serial]
    fn concurrent_toggles_of_one_skill_keep_both_apps() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("race"), "race");
        let row = skill_row("race");
        db.save_skill(&row).unwrap();
        let apps = [AppType::Claude, AppType::Codex];

        for round in 0..20 {
            db.update_skill_apps(&row.id, &SkillApps::default())
                .unwrap();
            for app in &apps {
                SkillService::remove_from_app("race", app).unwrap();
            }

            let start = Arc::new(std::sync::Barrier::new(apps.len()));
            let handles: Vec<_> = apps
                .iter()
                .cloned()
                .map(|app| {
                    let (db, start, id) = (db.clone(), start.clone(), row.id.clone());
                    std::thread::spawn(move || {
                        start.wait();
                        SkillService::toggle_app(&db, &id, &app, true)
                    })
                })
                .collect();
            for handle in handles {
                handle.join().unwrap().unwrap();
            }

            let stored = db.get_installed_skill(&row.id).unwrap().unwrap();
            for app in &apps {
                assert!(
                    stored.apps.is_enabled_for(app),
                    "round {round}: the {app:?} flag was lost"
                );
                assert!(
                    app_link(app, "race").join("SKILL.md").exists(),
                    "round {round}: race is not linked into {app:?}"
                );
            }
        }
    }

    #[test]
    #[serial_test::serial]
    fn a_toggle_made_while_an_update_downloads_survives_it() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("upd-race"), "old");
        let row = skill_row("upd-race"); // enabled for Claude only
        db.save_skill(&row).unwrap();
        SkillService::sync_to_app_dir("upd-race", &AppType::Claude).unwrap();

        // update_skill reads the row, then downloads; meanwhile Codex is turned on.
        let read_before = db.get_installed_skill(&row.id).unwrap().unwrap();
        SkillService::toggle_app(&db, &row.id, &AppType::Codex, true).unwrap();

        let download = download_with("upd-race", "new");
        let updated =
            SkillService::update_downloaded(&db, &read_before, &download, &repo(), "main".into())
                .expect("update applies");
        let _ = fs::remove_dir_all(&download);

        let stored = db.get_installed_skill(&row.id).unwrap().unwrap();
        for apps in [&updated.apps, &stored.apps] {
            assert!(apps.is_enabled_for(&AppType::Claude), "{apps:?}");
            assert!(apps.is_enabled_for(&AppType::Codex), "{apps:?}");
        }
        assert_eq!(
            fs::read_to_string(ssot.join("upd-race/extra.txt")).unwrap(),
            "new"
        );
        assert_eq!(
            fs::read_to_string(app_link(&AppType::Codex, "upd-race").join("extra.txt")).unwrap(),
            "new"
        );
    }

    #[test]
    #[serial_test::serial]
    fn an_update_does_not_bring_back_a_skill_uninstalled_during_its_download() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("upd-gone"), "old");
        let row = skill_row("upd-gone");
        db.save_skill(&row).unwrap();

        let read_before = db.get_installed_skill(&row.id).unwrap().unwrap();
        SkillService::uninstall(&db, &row.id).unwrap();

        let download = download_with("upd-gone", "new");
        let err =
            SkillService::update_downloaded(&db, &read_before, &download, &repo(), "main".into())
                .expect_err("the skill is gone");
        let _ = fs::remove_dir_all(&download);
        assert!(format!("{err:#}").contains("not found"), "{err:#}");
        assert!(db.get_installed_skill(&row.id).unwrap().is_none());
        assert!(!ssot.join("upd-gone").exists());
    }

    /// Two installs of one skill for different apps both download first; the
    /// second must enable its app on the row the first one wrote.
    #[test]
    #[serial_test::serial]
    fn an_install_finishing_during_another_download_keeps_its_app() {
        let (_home, db) = setup();
        let skill = discoverable("dual");
        for app in [AppType::Claude, AppType::Codex] {
            SkillService::install_downloaded(
                &db,
                &skill,
                &app,
                download_with("dual", "dual"),
                "main".into(),
                Path::new("dual"),
                "dual",
            )
            .expect("install");
        }

        let stored = db.get_installed_skill(&skill.key).unwrap().unwrap();
        assert!(stored.apps.is_enabled_for(&AppType::Claude), "{stored:?}");
        assert!(stored.apps.is_enabled_for(&AppType::Codex), "{stored:?}");
        assert!(app_link(&AppType::Claude, "dual").join("SKILL.md").exists());
        assert!(app_link(&AppType::Codex, "dual").join("SKILL.md").exists());
    }

    #[test]
    #[serial_test::serial]
    fn an_install_after_another_repo_took_the_name_during_its_download_conflicts() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("taken"), "theirs");
        let mut theirs = skill_row("taken");
        theirs.id = "other/repo:taken".into();
        theirs.repo_owner = Some("other".into());
        db.save_skill(&theirs).unwrap();

        let err = SkillService::install_downloaded(
            &db,
            &discoverable("taken"),
            &AppType::Claude,
            download_with("taken", "ours"),
            "main".into(),
            Path::new("taken"),
            "taken",
        )
        .expect_err("conflict");
        assert!(
            format!("{err:#}").contains("SKILL_DIRECTORY_CONFLICT"),
            "{err:#}"
        );
        assert_eq!(
            fs::read_to_string(ssot.join("taken/extra.txt")).unwrap(),
            "theirs"
        );
    }

    /// Every mutation entry point waits while the lock is held, then runs.
    #[test]
    #[serial_test::serial]
    fn every_skill_mutation_waits_for_the_mutation_lock() {
        let (home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        for name in ["held-a", "held-b", "held-c"] {
            write_skill_md(&ssot.join(name), name);
            db.save_skill(&skill_row(name)).unwrap();
        }
        let zip_path = home.path().join("lock.zip");
        {
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
            writer
                .start_file("zipped/SKILL.md", zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"---\nname: zipped\n---\n").unwrap();
            writer.finish().unwrap();
        }
        let update_download = download_with("held-c", "new");
        let install_download = download_with("fresh", "fresh");
        let read_before = db
            .get_installed_skill("owner/repo:held-c")
            .unwrap()
            .unwrap();

        type Mutation = Box<dyn FnOnce(&Arc<Database>) + Send>;
        let mutations: Vec<(&str, Mutation)> = vec![
            (
                "toggle",
                Box::new(|db: &Arc<Database>| {
                    let _ =
                        SkillService::toggle_app(db, "owner/repo:held-a", &AppType::Codex, true);
                }),
            ),
            (
                "uninstall",
                Box::new(|db: &Arc<Database>| {
                    let _ = SkillService::uninstall(db, "owner/repo:held-b");
                }),
            ),
            (
                "install",
                Box::new(move |db: &Arc<Database>| {
                    let _ = SkillService::install_downloaded(
                        db,
                        &discoverable("fresh"),
                        &AppType::Claude,
                        install_download,
                        "main".into(),
                        Path::new("fresh"),
                        "fresh",
                    );
                }),
            ),
            (
                "update",
                Box::new(move |db: &Arc<Database>| {
                    let _ = SkillService::update_downloaded(
                        db,
                        &read_before,
                        &update_download,
                        &repo(),
                        "main".into(),
                    );
                    let _ = fs::remove_dir_all(&update_download);
                }),
            ),
            (
                "zip install",
                Box::new(move |db: &Arc<Database>| {
                    let _ = SkillService::install_from_zip(db, &zip_path, &AppType::Claude);
                }),
            ),
            (
                "import",
                Box::new(|db: &Arc<Database>| {
                    let _ = SkillService::import_from_apps(db, Vec::new());
                }),
            ),
            (
                "restore",
                Box::new(|db: &Arc<Database>| {
                    let _ = SkillService::restore_from_backup(db, "missing", &AppType::Claude);
                }),
            ),
            (
                "migrate storage",
                Box::new(|db: &Arc<Database>| {
                    let _ = SkillService::migrate_storage(db, SkillStorageLocation::CcSwitch);
                }),
            ),
            (
                "recover migration",
                Box::new(|db: &Arc<Database>| {
                    let _ = SkillService::recover_interrupted_storage_migration(db);
                }),
            ),
            (
                "sync to app",
                Box::new(|db: &Arc<Database>| {
                    let _ = SkillService::sync_to_app(db, &AppType::Claude);
                }),
            ),
            (
                "first-launch migration",
                Box::new(|db: &Arc<Database>| {
                    let _ = migrate_skills_to_ssot(db);
                }),
            ),
            (
                "sync snapshot restore",
                Box::new(|db: &Arc<Database>| {
                    // A valid snapshot: an invalid one is refused before the lock.
                    let sql = db.export_sql_string_for_sync().unwrap();
                    let zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()))
                        .finish()
                        .unwrap()
                        .into_inner();
                    let _ =
                        crate::services::sync_protocol::apply_snapshot(db, sql.as_bytes(), &zip);
                }),
            ),
        ];
        let expected: HashSet<&str> = mutations.iter().map(|(name, _)| *name).collect();

        let guard = SkillService::lock_mutations();
        let (done_tx, done_rx) = mpsc::channel::<&str>();
        let threads: Vec<_> = mutations
            .into_iter()
            .map(|(name, mutation)| {
                let (db, done_tx) = (db.clone(), done_tx.clone());
                std::thread::spawn(move || {
                    mutation(&db);
                    let _ = done_tx.send(name);
                })
            })
            .collect();
        let ran_while_locked = done_rx.recv_timeout(Duration::from_millis(500)).ok();

        // Let every thread finish before asserting: none may outlive the test
        // home and write into the real one.
        drop(guard);
        for thread in threads {
            thread.join().expect("mutation thread");
        }
        assert_eq!(
            ran_while_locked, None,
            "a skill mutation ran while the lock was held"
        );
        let finished: HashSet<&str> = done_rx.try_iter().collect();
        assert_eq!(finished, expected);
    }
}

/// CCS-257: batch updates download each repository once; update backups have
/// their own retention and do not push out the backups of uninstalled skills.
#[cfg(test)]
mod batch_update_tests {
    use super::staged_write_tests::{setup, skill_row, write_skill_md};
    use super::*;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn repo() -> SkillRepo {
        SkillRepo {
            owner: "owner".into(),
            name: "repo".into(),
            branch: "main".into(),
            enabled: true,
        }
    }

    /// A GitHub archive of owner/repo@main holding `dirs`.
    fn repo_archive(dirs: &[&str], body: &str) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for dir in dirs {
            let files = [
                (
                    "SKILL.md",
                    format!("---\nname: {dir}\ndescription: d\n---\n"),
                ),
                ("extra.txt", body.to_string()),
            ];
            for (file, content) in files {
                writer
                    .start_file(
                        format!("repo-main/{dir}/{file}"),
                        zip::write::SimpleFileOptions::default(),
                    )
                    .unwrap();
                writer.write_all(content.as_bytes()).unwrap();
            }
        }
        writer.finish().unwrap().into_inner()
    }

    /// Serves `archive` to every request and counts the requests.
    fn spawn_archive_server(archive: Vec<u8>) -> (url::Url, Arc<AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                counter.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    archive.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&archive);
            }
        });
        (
            url::Url::parse(&format!("http://{addr}/")).unwrap(),
            requests,
        )
    }

    fn backup_kinds() -> Vec<String> {
        fs::read_dir(SkillService::get_backup_dir().unwrap())
            .unwrap()
            .flatten()
            .map(|entry| {
                let meta: serde_json::Value = serde_json::from_str(
                    &fs::read_to_string(entry.path().join("meta.json")).unwrap(),
                )
                .unwrap();
                meta["kind"].as_str().expect("kind recorded").to_string()
            })
            .collect()
    }

    fn count(kinds: &[String], kind: &str) -> usize {
        kinds.iter().filter(|k| *k == kind).count()
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn updating_five_skills_from_one_repo_downloads_it_once() {
        let _env = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        let dirs = ["one", "two", "three", "four", "five"];
        for dir in dirs {
            write_skill_md(&ssot.join(dir), "old");
            db.save_skill(&skill_row(dir)).unwrap();
        }
        let (base, requests) = spawn_archive_server(repo_archive(&dirs, "new"));
        let mut ids: Vec<String> = dirs.iter().map(|dir| format!("owner/repo:{dir}")).collect();
        ids.push("owner/repo:missing".into());

        let result = SkillService::new()
            .update_skills_from(&base, &db, &ids)
            .await
            .unwrap();

        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(result.updated.len(), 5);
        for dir in dirs {
            assert_eq!(
                fs::read_to_string(ssot.join(dir).join("extra.txt")).unwrap(),
                "new"
            );
        }
        assert_eq!(result.failed.len(), 1, "{:?}", result.failed);
        assert_eq!(result.failed[0].skill_id, "owner/repo:missing");
        assert!(result.failed[0].error.contains("not found"));
    }

    /// Clears the update failpoint when dropped, even if the test fails.
    struct PanicWhileUpdating;

    impl PanicWhileUpdating {
        fn on(skill_id: &str) -> Self {
            *PANIC_WHILE_UPDATING.lock().unwrap() = Some(skill_id.to_string());
            Self
        }
    }

    impl Drop for PanicWhileUpdating {
        fn drop(&mut self) {
            *PANIC_WHILE_UPDATING
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// CCS-257 follow-up: a panic while one skill is applied fails that skill
    /// only. A skill of the same repository applied before it stays updated.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_panic_while_applying_one_skill_fails_only_that_skill() {
        let _env = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        for dir in ["one", "two"] {
            write_skill_md(&ssot.join(dir), "old");
            db.save_skill(&skill_row(dir)).unwrap();
        }
        let (base, _requests) = spawn_archive_server(repo_archive(&["one", "two"], "new"));
        let _failpoint = PanicWhileUpdating::on("owner/repo:two");

        let ids = ["owner/repo:one".to_string(), "owner/repo:two".to_string()];
        let result = SkillService::new()
            .update_skills_from(&base, &db, &ids)
            .await
            .unwrap();

        let updated: Vec<&str> = result.updated.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(updated, ["owner/repo:one"]);
        assert_eq!(result.failed.len(), 1, "{:?}", result.failed);
        assert_eq!(result.failed[0].skill_id, "owner/repo:two");
        assert!(
            result.failed[0].error.contains("panicked"),
            "{}",
            result.failed[0].error
        );
        for (dir, body) in [("one", "new"), ("two", "old")] {
            assert_eq!(
                fs::read_to_string(ssot.join(dir).join("extra.txt")).unwrap(),
                body,
                "{dir}"
            );
        }
    }

    /// CCS-257 follow-up: a panic while one repository's skills are applied
    /// fails those skills only; the next repository is still updated.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_panic_in_one_repository_fails_only_its_skills() {
        let _env = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        write_skill_md(&ssot.join("one"), "old");
        db.save_skill(&skill_row("one")).unwrap();
        write_skill_md(&ssot.join("two"), "old");
        db.save_skill(&InstalledSkill {
            id: "owner/other:two".into(),
            repo_name: Some("other".into()),
            ..skill_row("two")
        })
        .unwrap();
        let (base, requests) = spawn_archive_server(repo_archive(&["one", "two"], "new"));
        let _failpoint = PanicWhileUpdating::on("owner/repo:one");

        let ids = ["owner/repo:one".to_string(), "owner/other:two".to_string()];
        let result = SkillService::new()
            .update_skills_from(&base, &db, &ids)
            .await
            .expect("a panic in one group does not fail the batch");

        assert_eq!(requests.load(Ordering::SeqCst), 2);
        let updated: Vec<&str> = result.updated.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(updated, ["owner/other:two"]);
        assert_eq!(
            fs::read_to_string(ssot.join("two").join("extra.txt")).unwrap(),
            "new"
        );
        assert_eq!(result.failed.len(), 1, "{:?}", result.failed);
        let failure = &result.failed[0];
        assert_eq!(
            (
                failure.skill_id.as_str(),
                failure.name.as_str(),
                failure.repo.as_str()
            ),
            ("owner/repo:one", "one", "owner/repo")
        );
        assert!(failure.error.contains("panicked"), "{}", failure.error);
        assert_eq!(
            fs::read_to_string(ssot.join("one").join("extra.txt")).unwrap(),
            "old"
        );
    }

    #[test]
    #[serial_test::serial]
    fn updates_do_not_push_out_the_backups_of_uninstalled_skills() {
        let (_home, db) = setup();
        let ssot = SkillService::get_ssot_dir().unwrap();
        for dir in ["gone-a", "gone-b", "gone-c"] {
            write_skill_md(&ssot.join(dir), dir);
            db.save_skill(&skill_row(dir)).unwrap();
            SkillService::uninstall(&db, &format!("owner/repo:{dir}")).unwrap();
        }
        let ids = |backups: Vec<SkillBackupEntry>| -> Vec<String> {
            backups.into_iter().map(|b| b.backup_id).collect()
        };
        let uninstalled = ids(SkillService::list_backups().unwrap());
        assert_eq!(uninstalled.len(), 3);

        write_skill_md(&ssot.join("busy"), "v0");
        db.save_skill(&skill_row("busy")).unwrap();
        for version in 1..=25 {
            let download = tempfile::tempdir().unwrap();
            write_skill_md(&download.path().join("busy"), &format!("v{version}"));
            let before = db.get_installed_skill("owner/repo:busy").unwrap().unwrap();
            SkillService::update_downloaded(&db, &before, download.path(), &repo(), "main".into())
                .unwrap();
        }

        let listed = ids(SkillService::list_backups().unwrap());
        assert_eq!(
            listed.len(),
            3,
            "update backups are not offered for restore"
        );
        for id in &uninstalled {
            assert!(listed.contains(id), "{id} was pushed out: {listed:?}");
        }
        let kinds = backup_kinds();
        assert_eq!(count(&kinds, "uninstall"), 3);
        assert_eq!(count(&kinds, "update"), SKILL_BACKUP_RETAIN_COUNT);
    }

    #[test]
    #[serial_test::serial]
    fn every_backup_records_its_kind_and_each_kind_keeps_its_newest() {
        let (_home, _db) = setup();
        let src = tempfile::tempdir().unwrap();
        write_skill_md(src.path(), "content");
        for i in 0..SKILL_BACKUP_RETAIN_COUNT + 2 {
            for kind in [SkillBackupKind::Uninstall, SkillBackupKind::Update] {
                SkillService::create_skill_backup(src.path(), &skill_row(&format!("s{i}")), kind)
                    .unwrap();
            }
        }

        let kinds = backup_kinds();
        assert_eq!(kinds.len(), 2 * SKILL_BACKUP_RETAIN_COUNT, "{kinds:?}");
        assert_eq!(count(&kinds, "uninstall"), SKILL_BACKUP_RETAIN_COUNT);
        assert_eq!(count(&kinds, "update"), SKILL_BACKUP_RETAIN_COUNT);
    }

    #[test]
    #[serial_test::serial]
    fn a_backup_written_before_kinds_existed_is_an_uninstall_backup() {
        let (_home, _db) = setup();
        let backup = SkillService::get_backup_dir()
            .unwrap()
            .join("20250101_000000_old");
        write_skill_md(&backup.join("skill"), "old");
        let meta = serde_json::json!({
            "skill": skill_row("old"),
            "backupCreatedAt": 1,
            "sourcePath": "/old",
        });
        fs::write(backup.join("meta.json"), meta.to_string()).unwrap();

        let listed = SkillService::list_backups().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].skill.directory, "old");
    }
}

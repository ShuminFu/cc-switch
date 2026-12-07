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
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::time::timeout;

use crate::app_config::{AppType, InstalledSkill, SkillApps, UnmanagedSkill};
use crate::config::get_app_config_dir;
use crate::database::Database;
use crate::error::format_skill_error;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillBackupMetadata {
    skill: InstalledSkill,
    backup_created_at: i64,
    source_path: String,
}

const SKILL_BACKUP_RETAIN_COUNT: usize = 20;

/// 仓库归档下载的大小上限（压缩后）
const MAX_SKILL_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
/// Skill 归档允许的最大条目数（解压时物化的符号链接副本也计入）
const MAX_SKILL_ARCHIVE_ENTRIES: usize = 50_000;
/// Skill 归档解压后的最大总字节数（含符号链接物化出的副本）
const MAX_SKILL_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
/// ZIP 中符号链接目标路径的最大长度（PATH_MAX）
const MAX_SYMLINK_TARGET_LEN: u64 = 4096;

/// 解压 Skill 归档时的资源上限
#[derive(Debug, Clone, Copy)]
struct ExtractLimits {
    max_entries: usize,
    max_total_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_SKILL_ARCHIVE_ENTRIES,
            max_total_bytes: MAX_SKILL_ARCHIVE_BYTES,
        }
    }
}

/// 一次解压已产生的条目数与字节数（归档条目 + 符号链接物化出的副本）
#[derive(Debug, Default)]
struct ExtractUsage {
    entries: usize,
    bytes: u64,
}

impl ExtractUsage {
    fn add_entries(&mut self, count: usize, limits: &ExtractLimits) -> Result<()> {
        self.entries = self.entries.saturating_add(count);
        if self.entries > limits.max_entries {
            return Err(archive_too_many_entries_error(limits.max_entries));
        }
        Ok(())
    }

    fn add_bytes(&mut self, count: u64, limits: &ExtractLimits) -> Result<()> {
        self.bytes = self.bytes.saturating_add(count);
        if self.bytes > limits.max_total_bytes {
            return Err(archive_too_large_error(limits.max_total_bytes));
        }
        Ok(())
    }

    /// 从 `reader` 复制到 `writer`：最多比剩余额度多读 1 字节即可判定超限，
    /// 超大条目不会写出超过上限的数据。
    fn copy_capped<R: std::io::Read, W: std::io::Write>(
        &mut self,
        reader: &mut R,
        writer: &mut W,
        limits: &ExtractLimits,
    ) -> Result<()> {
        use std::io::Read;

        let remaining = limits.max_total_bytes.saturating_sub(self.bytes);
        let copied = std::io::copy(
            &mut reader.by_ref().take(remaining.saturating_add(1)),
            writer,
        )?;
        self.add_bytes(copied, limits)
    }
}

fn archive_too_large_error(limit_bytes: u64) -> anyhow::Error {
    anyhow!(format_skill_error(
        "ARCHIVE_TOO_LARGE",
        &[("limitMb", &limit_bytes.div_ceil(1024 * 1024).to_string())],
        None,
    ))
}

fn archive_too_many_entries_error(limit: usize) -> anyhow::Error {
    anyhow!(format_skill_error(
        "ARCHIVE_TOO_MANY_ENTRIES",
        &[("limit", &limit.to_string())],
        None,
    ))
}

/// 是否为归档超出大小 / 条目上限的错误（见 [`archive_too_large_error`]、
/// [`archive_too_many_entries_error`]）。
fn is_archive_limit_error(err: &anyhow::Error) -> bool {
    serde_json::from_str::<serde_json::Value>(&err.to_string())
        .ok()
        .and_then(|value| value.get("code")?.as_str().map(str::to_owned))
        .is_some_and(|code| {
            matches!(
                code.as_str(),
                "ARCHIVE_TOO_LARGE" | "ARCHIVE_TOO_MANY_ENTRIES"
            )
        })
}

/// 读取 HTTP 响应体，超过 `limit` 字节立即失败：`content_length` 已超限时不读取，
/// 流式累积时最多只持有 `limit` 字节加当前这一块。
async fn collect_capped<S>(
    mut stream: S,
    content_length: Option<u64>,
    limit: u64,
) -> Result<Vec<u8>>
where
    S: futures::Stream<Item = reqwest::Result<bytes::Bytes>> + Unpin,
{
    use futures::StreamExt;

    if content_length.is_some_and(|len| len > limit) {
        return Err(archive_too_large_error(limit));
    }

    let capacity = content_length.unwrap_or(0).min(limit);
    let mut body = Vec::with_capacity(usize::try_from(capacity).unwrap_or(0));
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if (body.len() as u64).saturating_add(chunk.len() as u64) > limit {
            return Err(archive_too_large_error(limit));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// 把 ZIP 条目名规范化为安全的相对路径：拒绝 `..`、绝对路径和盘符前缀，忽略 `.`。
///
/// 仅靠 `enclosed_name()` 不够：它允许不越界的内部 `..`（如 `repo-main/../x`），
/// 去掉根目录前缀后就会变成 `../x`。
fn sanitize_zip_entry_path(path: &Path) -> Option<PathBuf> {
    let mut sanitized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => sanitized.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(sanitized)
}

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

impl Default for SkillService {
    fn default() -> Self {
        Self::new()
    }
}

impl SkillService {
    pub fn new() -> Self {
        Self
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
        let ssot_dir = Self::get_ssot_dir()?;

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

        // 检查数据库中是否已有同名 directory 的 skill（来自其他仓库）
        let existing_skills = db.get_all_installed_skills()?;
        for existing in existing_skills.values() {
            if existing.directory.eq_ignore_ascii_case(&install_name) {
                // 检查是否来自同一仓库
                let same_repo = existing.repo_owner.as_deref() == Some(&skill.repo_owner)
                    && existing.repo_name.as_deref() == Some(&skill.repo_name);
                if same_repo {
                    // 同一仓库的同名 skill，返回现有记录（可能需要更新启用状态）
                    let mut updated = existing.clone();
                    updated.apps.set_enabled_for(current_app, true);
                    db.save_skill(&updated)?;
                    Self::sync_to_app_dir(&updated.directory, current_app)?;
                    log::info!(
                        "Skill {} 已存在，更新 {:?} 启用状态",
                        updated.name,
                        current_app
                    );
                    return Ok(updated);
                } else {
                    // 不同仓库的同名 skill，报错
                    return Err(anyhow!(format_skill_error(
                        "SKILL_DIRECTORY_CONFLICT",
                        &[
                            ("directory", &install_name),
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
            }
        }

        let dest = ssot_dir.join(&install_name);

        let mut repo_branch = skill.repo_branch.clone();

        // 已有完整的 SSOT 目录（含 SKILL.md，例如由 `skills` CLI 安装）则直接采用；
        // 缺少 SKILL.md 的残留目录视为过期内容，重新下载并原子替换。
        if !dest.join("SKILL.md").is_file() {
            let repo = SkillRepo {
                owner: skill.repo_owner.clone(),
                name: skill.repo_name.clone(),
                branch: skill.repo_branch.clone(),
                enabled: true,
            };

            // 下载仓库
            let (temp_dir, used_branch) = timeout(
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
            })??;
            repo_branch = used_branch;

            // 复制到 SSOT
            let repo_root = temp_dir.path();
            let source =
                Self::resolve_skill_source_dir(repo_root, &skill.directory).ok_or_else(|| {
                    let missing = repo_root.join(&source_rel).display().to_string();
                    anyhow!(format_skill_error(
                        "SKILL_DIR_NOT_FOUND",
                        &[("path", &missing)],
                        Some("checkRepoUrl"),
                    ))
                })?;

            let canonical_temp = repo_root
                .canonicalize()
                .unwrap_or_else(|_| repo_root.to_path_buf());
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

            Self::install_dir_atomically(&canonical_source, &dest)?;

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
        let content_hash = Self::compute_dir_hash(&dest).map(Some).unwrap_or_else(|e| {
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
            directory: install_name.clone(),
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
        Self::sync_to_app_dir(&install_name, current_app)?;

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
        // 获取 skill 信息
        let skill = db
            .get_installed_skill(id)?
            .ok_or_else(|| anyhow!("Skill not found: {id}"))?;

        let backup_path =
            Self::create_uninstall_backup(&skill)?.map(|path| path.to_string_lossy().to_string());

        // 从所有应用目录删除：已启用的应用中条目由 CC Switch 放置，直接删除；
        // 其余应用只删除 CC Switch 放置的条目，保留用户自己的同名目录。
        // 此时 SSOT 副本尚未删除，所有权判断所需的哈希比对仍可进行。
        for app in AppType::all() {
            if skill.apps.is_enabled_for(&app) {
                let _ = Self::remove_from_app(&skill.directory, &app);
            } else {
                let _ = Self::remove_from_app_if_owned(&skill.directory, &app);
            }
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
    pub async fn check_updates(&self, db: &Arc<Database>) -> Result<Vec<SkillUpdateInfo>> {
        let skills = db.get_all_installed_skills()?;
        let mut updates = Vec::new();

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
                    continue;
                }
                Err(_) => {
                    log::warn!("检查更新时下载 {}/{} 超时", owner, name);
                    continue;
                }
            };

            let repo_root = temp_dir.path();

            // 扫描仓库中的所有 Skill 目录
            let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
            let _ = self.scan_dir_recursive(repo_root, repo_root, &repo, &mut remote_skills);

            for skill in group_skills {
                // 在远程仓库中找到匹配的 Skill 目录
                let remote_match = remote_skills.iter().find(|rs| {
                    // 匹配方式：安装名称的最后一段
                    let remote_install_name =
                        rs.directory.rsplit('/').next().unwrap_or(&rs.directory);
                    remote_install_name.eq_ignore_ascii_case(&skill.directory)
                });

                let remote_skill_dir = match remote_match {
                    Some(rs) => match Self::resolve_skill_source_dir(repo_root, &rs.directory) {
                        Some(path) => path,
                        None => continue,
                    },
                    None => continue,
                };

                let remote_hash = match Self::compute_dir_hash(&remote_skill_dir) {
                    Ok(h) => h,
                    Err(e) => {
                        log::warn!("计算远程哈希失败 {}: {e}", skill.id);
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
        }

        Ok(updates)
    }

    /// 更新单个 Skill（重新下载并替换本地文件）
    pub async fn update_skill(&self, db: &Arc<Database>, skill_id: &str) -> Result<InstalledSkill> {
        let skill = db
            .get_installed_skill(skill_id)?
            .ok_or_else(|| anyhow!("Skill not found: {skill_id}"))?;

        let (owner, name, branch) = match (&skill.repo_owner, &skill.repo_name) {
            (Some(o), Some(n)) => (
                o.clone(),
                n.clone(),
                skill
                    .repo_branch
                    .clone()
                    .unwrap_or_else(|| "main".to_string()),
            ),
            _ => return Err(anyhow!("Cannot update local skill: {skill_id}")),
        };

        let repo = SkillRepo {
            owner: owner.clone(),
            name: name.clone(),
            branch: branch.clone(),
            enabled: true,
        };

        // 下载仓库
        let (temp_dir, used_branch) = timeout(
            std::time::Duration::from_secs(60),
            self.download_repo(&repo),
        )
        .await
        .map_err(|_| {
            anyhow!(format_skill_error(
                "DOWNLOAD_TIMEOUT",
                &[("owner", &owner), ("name", &name), ("timeout", "60")],
                Some("checkNetwork"),
            ))
        })??;
        let repo_root = temp_dir.path();

        // 在解压的仓库中查找 Skill 源目录
        let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
        let _ = self.scan_dir_recursive(repo_root, repo_root, &repo, &mut remote_skills);

        let remote_match = remote_skills
            .iter()
            .find(|rs| {
                let remote_install_name = rs.directory.rsplit('/').next().unwrap_or(&rs.directory);
                remote_install_name.eq_ignore_ascii_case(&skill.directory)
            })
            .ok_or_else(|| {
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &skill.directory)],
                    Some("checkRepoUrl"),
                ))
            })?;

        let source = Self::resolve_skill_source_dir(repo_root, &remote_match.directory)
            .ok_or_else(|| {
                let missing = repo_root
                    .join(&remote_match.directory)
                    .display()
                    .to_string();
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &missing)],
                    Some("checkRepoUrl"),
                ))
            })?;

        Self::apply_skill_update(db, &skill, &source, &owner, &name, used_branch)
    }

    /// 用已下载的新版本替换 SSOT 中的 Skill 并更新数据库记录。
    ///
    /// 替换前先备份；SSOT 目录存在但备份失败时中止，不触碰文件和数据库。
    /// 新内容先复制到同级临时目录再原子替换，复制失败时旧文件和数据库记录保持不变。
    fn apply_skill_update(
        db: &Arc<Database>,
        skill: &InstalledSkill,
        source: &Path,
        owner: &str,
        name: &str,
        used_branch: String,
    ) -> Result<InstalledSkill> {
        let dest = Self::get_ssot_dir()?.join(&skill.directory);

        if let Err(err) = Self::create_uninstall_backup(skill) {
            if dest.exists() || Self::is_symlink(&dest) {
                log::error!(
                    "更新前备份 Skill {} 失败，已中止更新: {err:#}",
                    skill.directory
                );
                return Err(err.context(format!(
                    "更新前备份 Skill {} 失败，已中止更新",
                    skill.directory
                )));
            }
            log::warn!("更新前备份 Skill {} 失败: {err:#}", skill.directory);
        }

        Self::install_dir_atomically(source, &dest)?;

        // 计算新哈希 + 解析新元数据
        let new_hash = Self::compute_dir_hash(&dest).ok();
        let skill_md = dest.join("SKILL.md");
        let (new_name, new_description) = Self::read_skill_name_desc(&skill_md, &skill.directory);

        // 更新 readme_url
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

        db.save_skill(&updated_skill)?;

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

    /// 迁移 Skill 存储位置（在两个 SSOT 目录间移动文件）
    ///
    /// 安全策略：先移文件，后改设置。中途崩溃时设置仍指向旧目录。
    pub fn migrate_storage(
        db: &Arc<Database>,
        target: SkillStorageLocation,
    ) -> Result<MigrationResult> {
        let current = crate::settings::get_skill_storage_location();
        if current == target {
            return Ok(MigrationResult {
                migrated_count: 0,
                skipped_count: 0,
                errors: vec![],
            });
        }

        // 1. 解析旧目录和新目录（不改设置）
        let old_dir = Self::get_ssot_dir()?;
        let new_dir = match target {
            SkillStorageLocation::CcSwitch => get_app_config_dir().join("skills"),
            SkillStorageLocation::Unified => {
                crate::config::get_home_dir().join(".agents").join("skills")
            }
        };
        fs::create_dir_all(&new_dir)?;

        // 2. 逐个移动 skill 目录
        let skills = db.get_all_installed_skills()?;
        let mut result = MigrationResult {
            migrated_count: 0,
            skipped_count: 0,
            errors: vec![],
        };

        for skill in skills.values() {
            let src = old_dir.join(&skill.directory);
            let dst = new_dir.join(&skill.directory);

            if !src.exists() {
                result.skipped_count += 1;
                continue;
            }
            if dst.exists() {
                result.skipped_count += 1;
                continue;
            }

            // 优先 rename（同文件系统原子操作），失败则 copy+delete
            match fs::rename(&src, &dst) {
                Ok(()) => result.migrated_count += 1,
                Err(_) => match Self::copy_dir_recursive(&src, &dst) {
                    Ok(()) => {
                        let _ = fs::remove_dir_all(&src);
                        result.migrated_count += 1;
                    }
                    Err(e) => {
                        result.errors.push(format!("{}: {e}", skill.directory));
                    }
                },
            }
        }

        // 3. 文件移动完成后才持久化设置
        crate::settings::set_skill_storage_location(target)?;

        // 4. 刷新所有应用目录的 symlink（指向新 SSOT）
        for app in AppType::all() {
            let _ = Self::sync_to_app(db, &app);
        }

        log::info!(
            "Skill 存储迁移完成: {} 迁移, {} 跳过, {} 错误",
            result.migrated_count,
            result.skipped_count,
            result.errors.len()
        );

        Ok(result)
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

        Self::copy_dir_recursive(&backup_skill_dir, &restore_path)?;

        // 重新计算内容哈希
        restored_skill.content_hash = Self::compute_dir_hash(&restore_path).ok();

        if let Err(err) = db.save_skill(&restored_skill) {
            let _ = fs::remove_dir_all(&restore_path);
            return Err(err.into());
        }

        if !restored_skill.apps.is_empty() {
            if let Err(err) = Self::sync_to_app_dir(&restored_skill.directory, current_app) {
                let _ = db.delete_skill(&restored_skill.id);
                let _ = fs::remove_dir_all(&restore_path);
                return Err(err);
            }
        }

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
            // 目录名来自前端，按安装名规则校验（单段、无路径分隔符、不以点开头、无首尾空白）。
            let dir_name = match Self::sanitize_install_name(&selection.directory) {
                Some(name) if name == selection.directory => name,
                _ => {
                    log::warn!(
                        "Skip importing skill with invalid directory name: {:?}",
                        selection.directory
                    );
                    continue;
                }
            };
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

            // 复制到 SSOT
            let dest = ssot_dir.join(&dir_name);
            if !dest.exists() {
                Self::install_dir_atomically(&source, &dest)?;
            }

            // 解析元数据
            let skill_md = dest.join("SKILL.md");
            let (name, description) = Self::read_skill_name_desc(&skill_md, &dir_name);

            // 启用状态仅信任用户本次显式选择，不再根据“在哪些位置找到”自动推断。
            let apps = selection.apps;

            // 从 lock 文件提取仓库信息
            let (id, repo_owner, repo_name, repo_branch, readme_url) =
                build_repo_info_from_lock(&agents_lock, &dir_name);

            // 计算内容哈希
            let ssot_skill_dir = ssot_dir.join(&dir_name);
            let content_hash = Self::compute_dir_hash(&ssot_skill_dir).ok();

            // 创建记录
            let skill = InstalledSkill {
                id,
                name,
                description,
                directory: dir_name,
                repo_owner,
                repo_name,
                repo_branch,
                readme_url,
                apps,
                installed_at: chrono::Utc::now().timestamp(),
                content_hash,
                updated_at: 0,
            };

            // 保存到数据库
            db.save_skill(&skill)?;

            Self::link_imported_skill_into_new_apps(&skill);

            imported.push(skill);
        }

        log::info!("成功导入 {} 个 Skills", imported.len());

        Ok(imported)
    }

    /// 把刚导入的 Skill 同步到用户勾选、但目录中还没有同名条目的应用。
    ///
    /// 已存在的条目（包括导入来源本身）一律不动；同步失败只记录警告，不影响导入结果。
    fn link_imported_skill_into_new_apps(skill: &InstalledSkill) {
        for app in skill.apps.enabled_apps() {
            let entry = match Self::get_app_skills_dir(&app) {
                Ok(dir) => dir.join(&skill.directory),
                Err(err) => {
                    log::warn!(
                        "导入后同步 Skill {} 到 {app:?} 失败: {err:#}",
                        skill.directory
                    );
                    continue;
                }
            };
            match fs::symlink_metadata(&entry) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    if let Err(err) = Self::sync_to_app_dir(&skill.directory, &app) {
                        log::warn!(
                            "导入后同步 Skill {} 到 {app:?} 失败: {err:#}",
                            skill.directory
                        );
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    log::warn!("检查 {} 失败，跳过导入后同步: {err}", entry.display());
                }
            }
        }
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
        Self::install_dir_atomically(source, dest)
    }

    /// 以原子替换的方式把 Skill 目录安装到 `dest`。
    fn install_dir_atomically(source: &Path, dest: &Path) -> Result<()> {
        Self::install_dir_atomically_with(source, dest, Self::copy_dir_recursive)
    }

    /// 先把 `source` 复制到 `dest` 的同级暂存目录，再通过 rename 换入：
    /// 已有的 `dest` 会先被挪到同级 `.old-*` 目录，换入失败时还原，成功后再删除。
    /// 任何一步失败都不会留下半写的 `dest`，也不会残留暂存目录。
    fn install_dir_atomically_with(
        source: &Path,
        dest: &Path,
        copy: impl Fn(&Path, &Path) -> Result<()>,
    ) -> Result<()> {
        if !source.join("SKILL.md").is_file() {
            return Err(anyhow!(
                "Skill 源目录缺少 SKILL.md，拒绝安装以避免覆盖目标目录: {}",
                source.display()
            ));
        }

        let parent = dest
            .parent()
            .ok_or_else(|| anyhow!("Invalid skill destination: {}", dest.display()))?;
        fs::create_dir_all(parent)?;

        let name = Self::sanitize_backup_segment(
            &dest
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
        );
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let pid = std::process::id();
        let staging = parent.join(format!(".{name}.tmp-{pid}-{nonce}"));
        let old = parent.join(format!(".{name}.old-{pid}-{nonce}"));

        if staging.exists() || Self::is_symlink(&staging) {
            Self::remove_path(&staging)?;
        }

        if let Err(err) = copy(source, &staging) {
            let _ = Self::remove_path(&staging);
            return Err(err);
        }

        let had_previous = dest.exists() || Self::is_symlink(dest);
        if had_previous {
            if let Err(err) = fs::rename(dest, &old) {
                let _ = Self::remove_path(&staging);
                return Err(anyhow::Error::from(err).context(format!(
                    "移走旧 Skill 目录失败: {} -> {}",
                    dest.display(),
                    old.display()
                )));
            }
        }

        if let Err(err) = fs::rename(&staging, dest) {
            if had_previous {
                if let Err(restore_err) = fs::rename(&old, dest) {
                    log::error!(
                        "还原旧 Skill 目录失败，旧内容保留在 {}: {restore_err}",
                        old.display()
                    );
                }
            }
            let _ = Self::remove_path(&staging);
            return Err(anyhow::Error::from(err).context(format!(
                "替换 Skill 目录失败: {} -> {}",
                staging.display(),
                dest.display()
            )));
        }

        if had_previous {
            if let Err(err) = Self::remove_path(&old) {
                log::warn!("清理旧 Skill 目录失败 {}: {err:#}", old.display());
            }
        }

        Ok(())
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

    /// 应用能否启用 Skill。`SkillApps` 没有 OpenClaw / Claude Desktop 的开关，
    /// 这些应用的启用状态恒为 false，CC Switch 不会为它们持久同步 Skill。
    fn app_can_enable_skills(app: &AppType) -> bool {
        SkillApps::only(app).is_enabled_for(app)
    }

    /// 判断应用目录中的同名条目是否可视为 CC Switch 放置的（因而可以删除）。
    ///
    /// - 符号链接 / junction：始终可删（只删链接本身，不触及任何内容，
    ///   也覆盖存储位置迁移后仍指向旧 SSOT 的链接）；
    /// - 真实目录：仅当该应用可以启用 Skill、且内容哈希与 SSOT 中的同名副本一致时才算
    ///   （Copy 模式或 Auto 回退复制产生的副本）；SSOT 副本缺失、目录内含符号链接
    ///   或哈希失败时一律视为外部内容。无法启用 Skill 的应用（OpenClaw）中不会有 CC Switch 的副本，其中与 SSOT 一致的
    ///   真实目录通常正是"从应用导入"时的来源目录；
    /// - 其他（普通文件等）：CC Switch 从不创建，视为外部内容。
    fn is_owned_app_entry(path: &Path, ssot_dir: &Path, directory: &str, app: &AppType) -> bool {
        if Self::is_symlink(path) {
            return true;
        }
        if !Self::app_can_enable_skills(app) || !path.is_dir() {
            return false;
        }

        let ssot_path = ssot_dir.join(directory);
        if !ssot_path.is_dir() {
            return false;
        }

        // CC Switch 的复制副本由 copy_dir_recursive 生成，内部链接都已展开为真实内容；
        // 含链接的目录必然不是它的副本。先排除这类目录，也避免 compute_dir_hash 跟随
        // 外部目录里指向祖先的链接（如两个 `x -> .`）陷入指数级遍历。
        if !matches!(Self::dir_tree_contains_symlink(path), Ok(false)) {
            return false;
        }

        match (
            Self::compute_dir_hash(path),
            Self::compute_dir_hash(&ssot_path),
        ) {
            (Ok(entry_hash), Ok(ssot_hash)) => entry_hash == ssot_hash,
            _ => false,
        }
    }

    /// 目录树中是否含有符号链接 / junction（遍历时不跟随链接）。
    fn dir_tree_contains_symlink(dir: &Path) -> Result<bool> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Ok(true);
            }
            if file_type.is_dir() && Self::dir_tree_contains_symlink(&entry.path())? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 仅当应用目录中的同名条目归 CC Switch 所有时才删除（见 [`Self::is_owned_app_entry`]），
    /// 外部内容保留并记录警告。返回是否删除了条目。
    fn remove_from_app_if_owned(directory: &str, app: &AppType) -> Result<bool> {
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(false);
        }

        let skill_path = Self::get_app_skills_dir(app)?.join(directory);
        if !skill_path.exists() && !Self::is_symlink(&skill_path) {
            return Ok(false);
        }

        let ssot_dir = Self::get_ssot_dir()?;
        if !Self::is_owned_app_entry(&skill_path, &ssot_dir, directory, app) {
            log::warn!(
                "保留 {app:?} 中与 Skill {directory} 同名但非 CC Switch 创建的条目: {}",
                skill_path.display()
            );
            return Ok(false);
        }

        Self::remove_path(&skill_path)?;
        log::debug!("Skill {directory} 已从 {app:?} 删除");
        Ok(true)
    }

    /// 同步所有已启用的 Skills 到指定应用
    ///
    /// 应用目录中的清理遵循 SSOT 所有权规则：
    /// - 数据库中已知、但未对该应用启用的 Skill：仅移除 CC Switch 放置的条目
    ///   （符号链接，或可启用 Skill 的应用中与 SSOT 副本内容一致的复制目录，
    ///   见 [`Self::is_owned_app_entry`]）；其他同名真实目录属于用户或其他工具，
    ///   保留并记录警告；
    /// - 指向 SSOT 但数据库中没有记录的符号链接：CcSwitch 模式下 SSOT
    ///   (`~/.cc-switch/skills`) 归 CC Switch 独占，直接移除；Unified 模式下 SSOT
    ///   (`~/.agents/skills`) 与 `skills` CLI 等其他工具共享，仅移除目标已不存在的悬空链接。
    ///
    /// 单个 Skill 的失败不会中断其余 Skill 的同步；所有失败汇总为一个错误返回。
    pub fn sync_to_app(db: &Arc<Database>, app: &AppType) -> Result<()> {
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(());
        }

        let skills = db.get_all_installed_skills()?;
        let ssot_dir = Self::get_ssot_dir()?;
        let app_dir = Self::get_app_skills_dir(app)?;
        let ssot_shared =
            crate::settings::get_skill_storage_location() == SkillStorageLocation::Unified;

        let indexed_skills: HashMap<String, &InstalledSkill> = skills
            .values()
            .map(|skill| (skill.directory.to_lowercase(), skill))
            .collect();

        let mut errors: Vec<String> = Vec::new();

        if app_dir.exists() {
            for entry in fs::read_dir(&app_dir)? {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(err) => {
                        errors.push(format!("{}: {err:#}", app_dir.display()));
                        continue;
                    }
                };
                let path = entry.path();
                let dir_name = entry.file_name().to_string_lossy().to_string();

                if dir_name.starts_with('.') {
                    continue;
                }

                let should_remove = match indexed_skills.get(&dir_name.to_lowercase()) {
                    Some(skill) if skill.apps.is_enabled_for(app) => false,
                    Some(skill) => {
                        let owned =
                            Self::is_owned_app_entry(&path, &ssot_dir, &skill.directory, app);
                        if !owned {
                            log::warn!(
                                "保留 {app:?} 中与 Skill {} 同名但非 CC Switch 创建的条目: {}",
                                skill.directory,
                                path.display()
                            );
                        }
                        owned
                    }
                    None => {
                        Self::is_symlink_to_ssot(&path, &ssot_dir)
                            && (!ssot_shared || !path.exists())
                    }
                };

                if should_remove {
                    if let Err(err) = Self::remove_path(&path) {
                        errors.push(format!("{dir_name}: {err:#}"));
                    }
                }
            }
        }

        for skill in skills.values() {
            if skill.apps.is_enabled_for(app) {
                if let Err(err) = Self::sync_to_app_dir(&skill.directory, app) {
                    errors.push(format!("{}: {err:#}", skill.directory));
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(anyhow!(
                "{} skill(s) failed to sync to {app:?}: {}",
                errors.len(),
                errors.join("; ")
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
        let scan_dir = temp_dir.path();
        let mut resolved_repo = repo.clone();
        resolved_repo.branch = resolved_branch;
        self.scan_dir_recursive(scan_dir, scan_dir, &resolved_repo, &mut skills)?;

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
        let meta: SkillMetadata = serde_yaml::from_str(front_matter).unwrap_or(SkillMetadata {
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
    /// 每个分支尝试都解压到独立的临时目录；返回的 `TempDir` 在 drop 时自动删除，
    /// 调用方须在使用解压内容期间持有它（超时/提前返回也会随之清理）。
    async fn download_repo(&self, repo: &SkillRepo) -> Result<(tempfile::TempDir, String)> {
        let mut branches = Vec::new();
        if !repo.branch.is_empty() && !repo.branch.eq_ignore_ascii_case("HEAD") {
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
            let url = format!(
                "https://github.com/{}/{}/archive/refs/heads/{}.zip",
                repo.owner, repo.name, branch
            );

            match self.download_and_extract(&url).await {
                Ok(temp_dir) => {
                    return Ok((temp_dir, branch.to_string()));
                }
                // 分支存在但归档超限：换分支重试只会重复下载，且后续分支的 404
                // 会掩盖真正的失败原因。
                Err(e) if is_archive_limit_error(&e) => return Err(e),
                Err(e) => {
                    last_error = Some(e);
                    continue;
                }
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("所有分支下载失败")))
    }

    /// 下载 GitHub 仓库 ZIP 并解压到新的临时目录
    ///
    /// 下载体积受 [`MAX_SKILL_DOWNLOAD_BYTES`] 限制；解压在阻塞线程池中进行，
    /// 不占用异步运行时。临时目录归解压任务所有：解压失败时随之删除；
    /// 调用方因超时被取消时任务仍会跑完，其结果（连同临时目录）随即被丢弃删除。
    async fn download_and_extract(&self, url: &str) -> Result<tempfile::TempDir> {
        let client = crate::proxy::http_client::get();
        let response = client.get(url).send().await?;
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

        let content_length = response.content_length();
        let bytes = collect_capped(
            std::pin::pin!(response.bytes_stream()),
            content_length,
            MAX_SKILL_DOWNLOAD_BYTES,
        )
        .await?;

        let temp_dir = tempfile::tempdir()?;
        tokio::task::spawn_blocking(move || {
            let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
            if archive.is_empty() {
                return Err(anyhow::anyhow!(format_skill_error(
                    "EMPTY_ARCHIVE",
                    &[],
                    Some("checkRepoUrl"),
                )));
            }
            Self::extract_archive_to_temp(archive, temp_dir, true, &ExtractLimits::default())
        })
        .await
        .map_err(|e| anyhow!("Skill 归档解压任务异常结束: {e}"))?
    }

    /// 把归档解压进 `temp_dir` 并物化其中的符号链接；失败时 `temp_dir` 随之删除。
    fn extract_archive_to_temp<R: std::io::Read + std::io::Seek>(
        mut archive: zip::ZipArchive<R>,
        temp_dir: tempfile::TempDir,
        strip_root: bool,
        limits: &ExtractLimits,
    ) -> Result<tempfile::TempDir> {
        let mut usage = ExtractUsage::default();
        let symlinks = Self::extract_zip_safely(
            &mut archive,
            temp_dir.path(),
            strip_root,
            limits,
            &mut usage,
        )?;
        Self::resolve_symlinks_in_dir(temp_dir.path(), &symlinks, limits, &mut usage)?;
        Ok(temp_dir)
    }

    /// 安全解压 ZIP：只写入 `dest` 之内，并限制条目数与解压总字节数。
    ///
    /// - 条目数超过 `limits.max_entries` 时直接以 `ARCHIVE_TOO_MANY_ENTRIES` 失败；
    /// - 含 `..`、绝对路径或盘符前缀的条目被跳过（见 [`sanitize_zip_entry_path`]）；
    /// - `strip_root` 时以首个条目的第一段为根目录（GitHub 归档的 `repo-branch/`）并去掉它，
    ///   根目录之外的条目被跳过；
    /// - 解压总字节数超过 `limits.max_total_bytes` 时以 `ARCHIVE_TOO_LARGE` 失败；
    /// - 符号链接条目不落盘，以 (位置, 目标) 返回，交给 [`Self::resolve_symlinks_in_dir`] 物化。
    fn extract_zip_safely<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
        dest: &Path,
        strip_root: bool,
        limits: &ExtractLimits,
        usage: &mut ExtractUsage,
    ) -> Result<Vec<(PathBuf, String)>> {
        use std::io::Read;

        usage.add_entries(archive.len(), limits)?;

        let root = if strip_root && !archive.is_empty() {
            archive
                .by_index(0)?
                .enclosed_name()
                .and_then(|name| sanitize_zip_entry_path(&name))
                .and_then(|name| name.components().next().map(|c| c.as_os_str().to_owned()))
        } else {
            None
        };

        let mut symlinks: Vec<(PathBuf, String)> = Vec::new();

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let Some(entry_path) = file
                .enclosed_name()
                .and_then(|name| sanitize_zip_entry_path(&name))
            else {
                log::warn!("跳过路径不安全的 ZIP 条目: {}", file.name());
                continue;
            };

            let relative_path = if strip_root {
                match root
                    .as_deref()
                    .and_then(|root| entry_path.strip_prefix(root).ok())
                {
                    Some(stripped) => stripped.to_path_buf(),
                    None => continue,
                }
            } else {
                entry_path
            };

            if relative_path.as_os_str().is_empty() {
                continue;
            }

            let outpath = dest.join(&relative_path);

            if file.is_symlink() {
                let mut target = String::new();
                file.by_ref()
                    .take(MAX_SYMLINK_TARGET_LEN + 1)
                    .read_to_string(&mut target)?;
                if target.len() as u64 > MAX_SYMLINK_TARGET_LEN {
                    log::warn!("Symlink 目标过长，跳过: {}", outpath.display());
                    continue;
                }
                symlinks.push((outpath, target.trim().to_string()));
            } else if file.is_dir() {
                fs::create_dir_all(&outpath)?;
            } else {
                if let Some(parent) = outpath.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut outfile = fs::File::create(&outpath)?;
                usage.copy_capped(&mut file, &mut outfile, limits)?;
            }
        }

        Ok(symlinks)
    }

    /// 递归复制目录
    fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<()> {
        fs::create_dir_all(dest)?;

        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            let dest_path = dest.join(entry.file_name());

            if path.is_dir() {
                Self::copy_dir_recursive(&path, &dest_path)?;
            } else {
                fs::copy(&path, &dest_path)?;
            }
        }

        Ok(())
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

    fn cleanup_old_skill_backups(dir: &Path) -> Result<()> {
        let mut entries = fs::read_dir(dir)?
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let metadata = entry.metadata().ok()?;
                if !metadata.is_dir() {
                    return None;
                }
                Some((entry.path(), metadata.modified().ok()))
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

    fn create_uninstall_backup(skill: &InstalledSkill) -> Result<Option<PathBuf>> {
        let Some(source_path) = Self::resolve_uninstall_backup_source(skill)? else {
            log::warn!(
                "Skill {} 卸载前未找到可备份的目录，将跳过备份",
                skill.directory
            );
            return Ok(None);
        };

        let backup_root = Self::get_backup_dir()?;
        let timestamp = Utc::now().format("%Y%m%d_%H%M%S");
        let slug = Self::sanitize_backup_segment(&skill.directory);
        let mut backup_path = backup_root.join(format!("{timestamp}_{slug}"));
        let mut counter = 1;
        while backup_path.exists() {
            backup_path = backup_root.join(format!("{timestamp}_{slug}_{counter}"));
            counter += 1;
        }

        let write_backup = || -> Result<()> {
            let skill_backup_dir = backup_path.join("skill");
            Self::copy_dir_recursive(&source_path, &skill_backup_dir)?;

            let metadata = SkillBackupMetadata {
                skill: skill.clone(),
                backup_created_at: Utc::now().timestamp(),
                source_path: source_path.to_string_lossy().to_string(),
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

        if let Err(err) = Self::cleanup_old_skill_backups(&backup_root) {
            log::warn!("清理旧 Skill 备份失败: {err:#}");
        }

        log::info!(
            "Skill {} 已在卸载前备份到 {}",
            skill.name,
            backup_path.display()
        );

        Ok(Some(backup_path))
    }

    /// 解析 ZIP 中的符号链接：将目标内容复制到 symlink 位置
    ///
    /// GitHub ZIP 归档保留了 symlink 元数据，解压时可通过 `is_symlink()` 检测。
    /// 此方法将 symlink 解析为实际文件/目录内容（而非创建真实 symlink），
    /// 以确保跨平台兼容且 skill 内容自包含。
    ///
    /// 指向仓库之外或指向自身祖先目录（如 `sub/loop -> ..`，复制会无限嵌套）的链接被跳过；
    /// 物化出的副本计入 `usage`，超过 `limits` 时失败。
    fn resolve_symlinks_in_dir(
        base_dir: &Path,
        symlinks: &[(PathBuf, String)],
        limits: &ExtractLimits,
        usage: &mut ExtractUsage,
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

            // 目标是链接自身的祖先目录（含仓库根目录）时，复制会把副本写进
            // 正在复制的目录树，无限嵌套。
            let canonical_link = match (parent.canonicalize(), link_path.file_name()) {
                (Ok(canonical_parent), Some(name)) => canonical_parent.join(name),
                _ => {
                    log::warn!("Symlink 位置无法解析，跳过: {}", link_path.display());
                    continue;
                }
            };
            if canonical_link.starts_with(&resolved) {
                log::warn!(
                    "Symlink 指向自身的祖先目录，跳过: {} -> {}",
                    link_path.display(),
                    target
                );
                continue;
            }

            // 复制目标内容到 symlink 位置
            if resolved.is_dir() {
                Self::copy_dir_capped(&resolved, link_path, limits, usage)?;
            } else if resolved.is_file() {
                if let Some(parent) = link_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                Self::copy_file_capped(&resolved, link_path, limits, usage)?;
            }
        }
        Ok(())
    }

    /// 递归复制目录，复制出的条目数与字节数计入 `usage`，超过 `limits` 时失败。
    fn copy_dir_capped(
        src: &Path,
        dest: &Path,
        limits: &ExtractLimits,
        usage: &mut ExtractUsage,
    ) -> Result<()> {
        usage.add_entries(1, limits)?;
        fs::create_dir_all(dest)?;

        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            let dest_path = dest.join(entry.file_name());

            if path.is_dir() {
                Self::copy_dir_capped(&path, &dest_path, limits, usage)?;
            } else {
                Self::copy_file_capped(&path, &dest_path, limits, usage)?;
            }
        }

        Ok(())
    }

    fn copy_file_capped(
        src: &Path,
        dest: &Path,
        limits: &ExtractLimits,
        usage: &mut ExtractUsage,
    ) -> Result<()> {
        usage.add_entries(1, limits)?;
        let mut reader = fs::File::open(src)?;
        let mut writer = fs::File::create(dest)?;
        usage.copy_capped(&mut reader, &mut writer, limits)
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
        // 解压到临时目录（TempDir 在函数返回时自动清理）
        let temp_dir = Self::extract_local_zip(zip_path)?;
        let temp_root = temp_dir.path();

        // 扫描所有包含 SKILL.md 的目录
        let skill_dirs = Self::scan_skills_in_dir(temp_root)?;

        if skill_dirs.is_empty() {
            return Err(anyhow!(format_skill_error(
                "NO_SKILLS_IN_ZIP",
                &[],
                Some("checkZipContent"),
            )));
        }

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
            // 当 SKILL.md 在 ZIP 根目录时，skill_dir == temp_root，
            // file_name() 会返回临时目录名（如 .tmpDZKGpF），需要回退到其他来源
            let install_name = {
                let dir_name = skill_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();

                if skill_dir == temp_root || dir_name.is_empty() || dir_name.starts_with('.') {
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

            // 复制到 SSOT（同名的未管理目录会被原子替换）
            let dest = ssot_dir.join(&install_name);
            Self::install_dir_atomically(&skill_dir, &dest)?;

            // 计算内容哈希
            let content_hash = Self::compute_dir_hash(&dest).ok();

            // 创建 InstalledSkill 记录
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
                content_hash,
                updated_at: 0,
            };

            // 保存到数据库
            db.save_skill(&skill)?;

            // 同步到当前应用目录
            Self::sync_to_app_dir(&install_name, current_app)?;

            log::info!(
                "Skill {} installed from ZIP, enabled for {:?}",
                skill.name,
                current_app
            );
            installed.push(skill);
        }

        Ok(installed)
    }

    /// 解压本地 ZIP 文件到临时目录（返回的 `TempDir` 在 drop 时自动删除）
    fn extract_local_zip(zip_path: &Path) -> Result<tempfile::TempDir> {
        let file = fs::File::open(zip_path)
            .with_context(|| format!("Failed to open ZIP file: {}", zip_path.display()))?;

        let archive = zip::ZipArchive::new(file)
            .with_context(|| format!("Failed to read ZIP file: {}", zip_path.display()))?;

        if archive.is_empty() {
            return Err(anyhow!(format_skill_error(
                "EMPTY_ARCHIVE",
                &[],
                Some("checkZipContent"),
            )));
        }

        let temp_dir = tempfile::tempdir()?;
        Self::extract_archive_to_temp(archive, temp_dir, false, &ExtractLimits::default())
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

    // ========== 导出为 ZIP ==========

    /// 将已安装的 Skills 导出为 ZIP，每个 Skill 一个顶层目录，可通过“从 ZIP 安装”重新导入。
    ///
    /// `directories` 中的每一项必须是已安装 Skill 的目录名（大小写不敏感，重复项只导出一次），
    /// 且其 SSOT 目录含 SKILL.md。返回导出的 Skill 数量。
    pub fn export_to_zip(db: &Arc<Database>, directories: &[String], dest: &Path) -> Result<usize> {
        if directories.is_empty() {
            return Err(anyhow!("未选择要导出的 Skill"));
        }

        let installed = db.get_all_installed_skills()?;
        let ssot_dir = Self::get_ssot_dir()?;
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for directory in directories {
            if Self::sanitize_install_name(directory).as_deref() != Some(directory.as_str()) {
                return Err(anyhow!(format_skill_error(
                    "INVALID_SKILL_DIRECTORY",
                    &[("directory", directory.as_str())],
                    None,
                )));
            }
            let skill = installed
                .values()
                .find(|skill| skill.directory.eq_ignore_ascii_case(directory))
                .ok_or_else(|| {
                    anyhow!(format_skill_error(
                        "SKILL_NOT_FOUND",
                        &[("directory", directory.as_str())],
                        None,
                    ))
                })?;
            if !seen.insert(skill.directory.to_lowercase()) {
                continue;
            }
            let source = ssot_dir.join(&skill.directory);
            if !source.join("SKILL.md").is_file() {
                return Err(anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &source.display().to_string())],
                    None,
                )));
            }
            entries.push((skill.directory.clone(), source));
        }

        crate::services::webdav_sync::archive::zip_dirs_to_file(&entries, dest)?;
        log::info!("已导出 {} 个 Skill 到 {}", entries.len(), dest.display());
        Ok(entries.len())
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
            .filter_map(|s| {
                let parts: Vec<&str> = s.source.splitn(2, '/').collect();
                if parts.len() != 2 {
                    return None;
                }
                let (owner, repo) = (parts[0].to_string(), parts[1].to_string());
                // 过滤非 GitHub 来源（如 "skills.volces.com"、"mcp-hub.momenta.works"）
                if owner.contains('.') || repo.contains('.') {
                    return None;
                }
                Some(SkillsShDiscoverableSkill {
                    key: s.id,
                    name: s.name,
                    directory: s.skill_id.clone(),
                    repo_owner: owner.clone(),
                    repo_name: repo.clone(),
                    repo_branch: "main".to_string(),
                    installs: s.installs,
                    readme_url: Some(format!("https://github.com/{}/{}", owner, repo)),
                })
            })
            .collect();

        Ok(SkillsShSearchResult {
            skills,
            total_count: resp.count,
            query: resp.query,
        })
    }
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
                SkillService::copy_dir_recursive(&path, &ssot_path)?;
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

    fn write_skill(dir: &Path, name: &str) {
        fs::create_dir_all(dir).expect("create skill dir");
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Test skill\n---\n"),
        )
        .expect("write SKILL.md");
    }

    /// 恢复进程级 CC_SWITCH_TEST_HOME；只负责恢复，互斥由 `#[serial_test::serial]` 提供。
    struct EnvGuard(Option<std::ffi::OsString>);
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn override_test_home(home: &Path) -> EnvGuard {
        let guard = EnvGuard(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", home);
        guard
    }

    #[test]
    // serial：与 backup/s3_sync/deeplink 等同样读写进程级 CC_SWITCH_TEST_HOME 的测试互斥，
    // EnvGuard 只负责恢复不提供互斥。
    #[serial_test::serial]
    fn get_app_skills_dir_honors_test_home_override() {
        // 回归：曾直呼 dirs::home_dir() 绕过 CC_SWITCH_TEST_HOME——Unix 上碰巧跟 $HOME
        // 一致所以测试能过，Windows 上 dirs 走 Known Folder API，测试隔离整体失效
        // （tests/skill_sync.rs 扫到 runner 真实用户目录）。
        let temp = tempdir().expect("tempdir");
        let _guard = override_test_home(temp.path());

        let dir =
            SkillService::get_app_skills_dir(&AppType::Claude).expect("resolve claude skills dir");
        assert!(
            dir.starts_with(temp.path()),
            "skills dir must live under the overridden test home, got {}",
            dir.display()
        );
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

    fn write_versioned_skill(dir: &Path, version: &str) {
        write_skill(dir, "Versioned");
        fs::write(dir.join("prompt.md"), version).expect("write prompt.md");
    }

    /// 收集目录下所有文件的相对路径与内容，用于逐字节比较。
    fn snapshot_dir(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(base: &Path, current: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            for entry in fs::read_dir(current).expect("read dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    let rel = path
                        .strip_prefix(base)
                        .expect("relative path")
                        .to_path_buf();
                    out.push((rel, fs::read(&path).expect("read file")));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
    }

    fn assert_no_staging_siblings(parent: &Path) {
        let leftovers: Vec<String> = fs::read_dir(parent)
            .expect("read parent dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .to_string()
            })
            .filter(|name| name.contains(".tmp-") || name.contains(".old-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "staging/old siblings should be cleaned up, found {leftovers:?}"
        );
    }

    #[test]
    fn install_dir_atomically_with_replaces_existing_dest() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let dest = temp.path().join("skills").join("foo");
        write_versioned_skill(&source, "v2");
        write_versioned_skill(&dest, "v1");
        fs::write(dest.join("stale.md"), "stale").expect("write stale file");

        SkillService::install_dir_atomically_with(&source, &dest, SkillService::copy_dir_recursive)
            .expect("atomic install should succeed");

        assert_eq!(snapshot_dir(&dest), snapshot_dir(&source));
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
    }

    #[test]
    fn install_dir_atomically_with_failing_copier_keeps_previous_dest() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let dest = temp.path().join("skills").join("foo");
        write_versioned_skill(&source, "v2");
        write_versioned_skill(&dest, "v1");
        let before = snapshot_dir(&dest);

        let err = SkillService::install_dir_atomically_with(&source, &dest, |_, staging| {
            fs::create_dir_all(staging)?;
            fs::write(staging.join("SKILL.md"), "partial")?;
            Err(anyhow!("simulated copy failure"))
        })
        .expect_err("copier failure should propagate");

        assert!(err.to_string().contains("simulated copy failure"));
        assert_eq!(
            snapshot_dir(&dest),
            before,
            "previous dest must be untouched"
        );
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
    }

    #[test]
    fn install_dir_atomically_with_rejects_source_without_skill_md() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let dest = temp.path().join("skills").join("foo");
        fs::create_dir_all(&source).expect("create source");
        fs::write(source.join("README.md"), "no manifest").expect("write README");
        write_versioned_skill(&dest, "v1");
        let before = snapshot_dir(&dest);

        let err = SkillService::install_dir_atomically_with(&source, &dest, |_, _| {
            panic!("copier must not run for an invalid source")
        })
        .expect_err("source without SKILL.md should be rejected");

        assert!(
            err.to_string().contains("SKILL.md"),
            "unexpected error: {err:#}"
        );
        assert_eq!(snapshot_dir(&dest), before);
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
    }

    #[test]
    fn install_dir_atomically_creates_missing_dest() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let dest = temp.path().join("skills").join("foo");
        write_versioned_skill(&source, "v1");

        SkillService::install_dir_atomically(&source, &dest).expect("atomic install");

        assert_eq!(snapshot_dir(&dest), snapshot_dir(&source));
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
    }

    #[cfg(unix)]
    #[test]
    fn install_dir_atomically_keeps_dest_when_real_copy_fails() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let dest = temp.path().join("skills").join("foo");
        write_versioned_skill(&source, "v2");
        // 悬空 symlink 会让 fs::copy 在复制中途以 ENOENT 失败（root 下 chmod 无效）。
        std::os::unix::fs::symlink("missing", source.join("broken")).expect("dangling symlink");
        write_versioned_skill(&dest, "v1");
        let before = snapshot_dir(&dest);

        SkillService::install_dir_atomically(&source, &dest)
            .expect_err("copy through a dangling symlink should fail");

        assert_eq!(snapshot_dir(&dest), before);
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
    }

    #[test]
    fn extract_local_zip_temp_dir_is_removed_on_drop() {
        use std::io::Write;

        let temp = tempdir().expect("tempdir");
        let zip_path = temp.path().join("skill.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip_path).expect("create zip"));
        writer
            .start_file("foo/SKILL.md", zip::write::SimpleFileOptions::default())
            .expect("start zip entry");
        writer
            .write_all(b"---\nname: foo\n---\n")
            .expect("write zip entry");
        writer.finish().expect("finish zip");

        let extracted = SkillService::extract_local_zip(&zip_path).expect("extract zip");
        let extracted_path = extracted.path().to_path_buf();
        assert!(extracted_path.join("foo").join("SKILL.md").is_file());

        drop(extracted);
        assert!(
            !extracted_path.exists(),
            "extracted temp dir should be deleted when the handle is dropped"
        );
    }

    fn remote_skill(directory: &str) -> InstalledSkill {
        InstalledSkill {
            id: format!("owner/repo:{directory}"),
            name: "Versioned".to_string(),
            description: None,
            directory: directory.to_string(),
            repo_owner: Some("owner".to_string()),
            repo_name: Some("repo".to_string()),
            repo_branch: Some("main".to_string()),
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 1,
            content_hash: Some("old-hash".to_string()),
            updated_at: 0,
        }
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn install_adopts_existing_ssot_dir_with_skill_md_without_downloading() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));

        let dest = SkillService::get_ssot_dir().expect("ssot dir").join("foo");
        write_versioned_skill(&dest, "v1");
        let before = snapshot_dir(&dest);

        let discoverable = DiscoverableSkill {
            key: "owner/repo:skills/foo".to_string(),
            name: "Versioned".to_string(),
            description: String::new(),
            directory: "skills/foo".to_string(),
            readme_url: None,
            repo_owner: "owner".to_string(),
            repo_name: "repo".to_string(),
            repo_branch: "main".to_string(),
        };

        // 含 SKILL.md 的 SSOT 目录（如 `skills` CLI 安装的）直接采用；若误走下载分支，
        // 会因无法从 github.com 获取 owner/repo 而失败。
        let installed = SkillService::new()
            .install(&db, &discoverable, &AppType::Claude)
            .await
            .expect("an SSOT folder with SKILL.md should be adopted without downloading");

        assert_eq!(installed.directory, "foo");
        assert_eq!(
            snapshot_dir(&dest),
            before,
            "adopted folder must be untouched"
        );
        assert!(db
            .get_installed_skill(&installed.id)
            .expect("query skill")
            .is_some());
        assert!(SkillService::get_app_skills_dir(&AppType::Claude)
            .expect("claude skills dir")
            .join("foo")
            .join("SKILL.md")
            .is_file());
    }

    fn assert_skill_row_unchanged(db: &Arc<Database>, expected: &InstalledSkill) {
        let row = db
            .get_installed_skill(&expected.id)
            .expect("query skill")
            .expect("skill row should still exist");
        assert_eq!(row.content_hash, expected.content_hash);
        assert_eq!(row.updated_at, expected.updated_at);
        assert_eq!(row.repo_branch, expected.repo_branch);
    }

    #[test]
    #[serial_test::serial]
    fn apply_skill_update_aborts_when_backup_fails() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));

        let dest = SkillService::get_ssot_dir().expect("ssot dir").join("foo");
        write_versioned_skill(&dest, "v1");
        let before = snapshot_dir(&dest);
        let skill = remote_skill("foo");
        db.save_skill(&skill).expect("save skill");

        // 备份目录位置被普通文件占用 → create_dir_all 失败。
        fs::write(get_app_config_dir().join("skill-backups"), "not a dir")
            .expect("block backup dir");

        let source = home.path().join("download").join("foo");
        write_versioned_skill(&source, "v2");

        let err =
            SkillService::apply_skill_update(&db, &skill, &source, "owner", "repo", "dev".into())
                .expect_err("update must abort when the pre-update backup fails");
        // The command layer renders the whole cause chain, as `{:#}` does; the OS cause must be in it.
        let message = format!("{err:#}");
        assert!(
            message.starts_with("更新前备份 Skill foo 失败") && message.contains("os error"),
            "unexpected error: {message}"
        );

        assert_eq!(snapshot_dir(&dest), before);
        assert_skill_row_unchanged(&db, &skill);
    }

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn apply_skill_update_copy_failure_keeps_files_and_row() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));

        let dest = SkillService::get_ssot_dir().expect("ssot dir").join("foo");
        write_versioned_skill(&dest, "v1");
        let before = snapshot_dir(&dest);
        let skill = remote_skill("foo");
        db.save_skill(&skill).expect("save skill");

        let source = home.path().join("download").join("foo");
        write_versioned_skill(&source, "v2");
        std::os::unix::fs::symlink("missing", source.join("broken")).expect("dangling symlink");

        SkillService::apply_skill_update(&db, &skill, &source, "owner", "repo", "dev".into())
            .expect_err("copy failure should abort the update");

        assert_eq!(snapshot_dir(&dest), before);
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
        assert_skill_row_unchanged(&db, &skill);
    }

    #[test]
    #[serial_test::serial]
    fn apply_skill_update_replaces_files_and_updates_row() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));

        let dest = SkillService::get_ssot_dir().expect("ssot dir").join("foo");
        write_versioned_skill(&dest, "v1");
        let skill = remote_skill("foo");
        db.save_skill(&skill).expect("save skill");

        let source = home.path().join("download").join("foo");
        write_versioned_skill(&source, "v2");

        let updated =
            SkillService::apply_skill_update(&db, &skill, &source, "owner", "repo", "dev".into())
                .expect("update should succeed");

        assert_eq!(snapshot_dir(&dest), snapshot_dir(&source));
        assert_no_staging_siblings(dest.parent().expect("dest parent"));
        assert_eq!(updated.repo_branch.as_deref(), Some("dev"));
        let row = db
            .get_installed_skill(&skill.id)
            .expect("query skill")
            .expect("skill row");
        assert_eq!(row.content_hash, updated.content_hash);
        assert_ne!(row.content_hash.as_deref(), Some("old-hash"));
        assert!(
            SkillService::list_backups()
                .expect("list backups")
                .iter()
                .any(|entry| entry.skill.id == skill.id),
            "the previous version should be backed up before replacement"
        );
    }

    enum ZipEntry<'a> {
        Dir(&'a str),
        File(&'a str, &'a [u8]),
        Symlink(&'a str, &'a str),
    }

    fn build_zip(entries: &[ZipEntry]) -> zip::ZipArchive<std::io::Cursor<Vec<u8>>> {
        use std::io::Write;

        let options = zip::write::SimpleFileOptions::default();
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for entry in entries {
            match entry {
                ZipEntry::Dir(name) => writer.add_directory(*name, options).expect("add dir"),
                ZipEntry::File(name, content) => {
                    writer.start_file(*name, options).expect("start file");
                    writer.write_all(content).expect("write file");
                }
                ZipEntry::Symlink(name, target) => writer
                    .add_symlink(*name, *target, options)
                    .expect("add symlink"),
            }
        }
        let bytes = writer.finish().expect("finish zip").into_inner();
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("read zip")
    }

    fn skill_error_code(err: &anyhow::Error) -> String {
        let value: serde_json::Value =
            serde_json::from_str(&err.to_string()).expect("structured skill error");
        value["code"].as_str().unwrap_or_default().to_string()
    }

    fn list_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn extract_zip_safely_skips_parent_dir_entries() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).expect("create dest");
        let mut archive = build_zip(&[
            ZipEntry::Dir("repo-main/"),
            ZipEntry::File("repo-main/ok.txt", b"ok"),
            ZipEntry::File("repo-main/../escape.txt", b"escape"),
            ZipEntry::File("repo-main/a/../../x", b"x"),
            ZipEntry::File("/abs.txt", b"abs"),
        ]);

        let symlinks = SkillService::extract_zip_safely(
            &mut archive,
            &dest,
            true,
            &ExtractLimits::default(),
            &mut ExtractUsage::default(),
        )
        .expect("extract");

        assert!(symlinks.is_empty());
        assert_eq!(list_names(&dest), vec!["ok.txt".to_string()]);
        assert_eq!(
            list_names(temp.path()),
            vec!["dest".to_string()],
            "nothing may be written next to the extraction directory"
        );
    }

    #[test]
    fn extract_zip_safely_strips_root_prefix() {
        let temp = tempdir().expect("tempdir");
        let mut archive = build_zip(&[
            ZipEntry::Dir("repo-main/"),
            ZipEntry::Dir("repo-main/skills/foo/"),
            ZipEntry::File("repo-main/skills/foo/SKILL.md", b"---\nname: foo\n---\n"),
            ZipEntry::File("repo-mainx/outside.txt", b"outside"),
            ZipEntry::File("other/outside.txt", b"outside"),
        ]);

        SkillService::extract_zip_safely(
            &mut archive,
            temp.path(),
            true,
            &ExtractLimits::default(),
            &mut ExtractUsage::default(),
        )
        .expect("extract");

        assert!(temp
            .path()
            .join("skills")
            .join("foo")
            .join("SKILL.md")
            .is_file());
        assert_eq!(
            list_names(temp.path()),
            vec!["skills".to_string()],
            "the root prefix is stripped and entries outside it are skipped"
        );
    }

    #[test]
    fn extract_zip_safely_rejects_too_many_entries() {
        let temp = tempdir().expect("tempdir");
        let mut archive = build_zip(&[
            ZipEntry::File("a", b"a"),
            ZipEntry::File("b", b"b"),
            ZipEntry::File("c", b"c"),
            ZipEntry::File("d", b"d"),
        ]);
        let limits = ExtractLimits {
            max_entries: 3,
            ..Default::default()
        };

        let err = SkillService::extract_zip_safely(
            &mut archive,
            temp.path(),
            false,
            &limits,
            &mut ExtractUsage::default(),
        )
        .expect_err("4 entries exceed the limit of 3");

        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_MANY_ENTRIES");
        assert!(list_names(temp.path()).is_empty(), "nothing is extracted");
    }

    #[test]
    fn extract_zip_safely_rejects_oversized_total() {
        let temp = tempdir().expect("tempdir");
        let big = vec![b'x'; 4096];
        let mut archive = build_zip(&[ZipEntry::File("big.bin", &big)]);
        let limits = ExtractLimits {
            max_total_bytes: 1024,
            ..Default::default()
        };

        let err = SkillService::extract_zip_safely(
            &mut archive,
            temp.path(),
            false,
            &limits,
            &mut ExtractUsage::default(),
        )
        .expect_err("4 KiB exceed the 1 KiB limit");

        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_LARGE");
        let written = fs::metadata(temp.path().join("big.bin"))
            .map(|meta| meta.len())
            .unwrap_or(0);
        assert!(
            written <= 1025,
            "at most one byte past the limit is written, got {written}"
        );
    }

    #[test]
    fn extract_archive_to_temp_removes_temp_dir_on_error() {
        let limits = ExtractLimits {
            max_entries: 1,
            ..Default::default()
        };
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let temp_path = temp_dir.path().to_path_buf();
        let archive = build_zip(&[ZipEntry::File("a", b"a"), ZipEntry::File("b", b"b")]);

        let err = SkillService::extract_archive_to_temp(archive, temp_dir, false, &limits)
            .expect_err("too many entries");

        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_MANY_ENTRIES");
        assert!(!temp_path.exists(), "the temp dir is removed on failure");

        let limits = ExtractLimits {
            max_total_bytes: 1,
            ..Default::default()
        };
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let temp_path = temp_dir.path().to_path_buf();
        let archive = build_zip(&[ZipEntry::File("a", b"too large")]);

        let err = SkillService::extract_archive_to_temp(archive, temp_dir, false, &limits)
            .expect_err("too large");

        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_LARGE");
        assert!(!temp_path.exists(), "the temp dir is removed on failure");
    }

    #[test]
    fn extract_archive_to_temp_materializes_in_tree_symlinks_and_skips_loops() {
        let archive = build_zip(&[
            ZipEntry::Dir("repo-main/"),
            ZipEntry::File("repo-main/shared/notes.md", b"shared notes"),
            ZipEntry::File("repo-main/skills/foo/SKILL.md", b"---\nname: foo\n---\n"),
            ZipEntry::Symlink("repo-main/skills/foo/shared", "../../shared"),
            ZipEntry::Symlink("repo-main/skills/foo/loop", ".."),
            ZipEntry::Symlink("repo-main/skills/foo/outside", "../../../.."),
        ]);
        let temp_dir = tempfile::tempdir().expect("tempdir");

        let extracted = SkillService::extract_archive_to_temp(
            archive,
            temp_dir,
            true,
            &ExtractLimits::default(),
        )
        .expect("extract");

        let foo = extracted.path().join("skills").join("foo");
        assert_eq!(
            fs::read_to_string(foo.join("shared").join("notes.md")).expect("read notes"),
            "shared notes",
            "in-tree directory links are materialized as copies"
        );
        assert!(
            !foo.join("shared").is_symlink(),
            "links are materialized, not recreated"
        );
        assert!(
            fs::symlink_metadata(foo.join("loop")).is_err(),
            "a link to its own ancestor is skipped"
        );
        assert!(
            fs::symlink_metadata(foo.join("outside")).is_err(),
            "a link leaving the archive is skipped"
        );
    }

    #[test]
    fn resolve_symlinks_in_dir_skips_ancestor_loop() {
        let temp = tempdir().expect("tempdir");
        let base = temp.path();
        fs::create_dir_all(base.join("sub")).expect("create sub");
        fs::write(base.join("sub").join("file.txt"), "content").expect("write file");
        let symlinks = vec![
            (base.join("sub").join("loop"), "..".to_string()),
            (base.join("sub").join("self"), ".".to_string()),
        ];

        SkillService::resolve_symlinks_in_dir(
            base,
            &symlinks,
            &ExtractLimits::default(),
            &mut ExtractUsage::default(),
        )
        .expect("loops are skipped, not fatal");

        assert!(fs::symlink_metadata(base.join("sub").join("loop")).is_err());
        assert!(fs::symlink_metadata(base.join("sub").join("self")).is_err());
        assert_eq!(list_names(&base.join("sub")), vec!["file.txt".to_string()]);
    }

    #[test]
    fn resolve_symlinks_in_dir_counts_materialized_bytes() {
        let temp = tempdir().expect("tempdir");
        let base = temp.path();
        fs::create_dir_all(base.join("data")).expect("create data");
        fs::write(base.join("data").join("blob.bin"), vec![0u8; 2048]).expect("write blob");
        let symlinks = vec![
            (base.join("first"), "data".to_string()),
            (base.join("second"), "data".to_string()),
        ];
        let limits = ExtractLimits {
            max_total_bytes: 3 * 1024,
            ..Default::default()
        };
        let mut usage = ExtractUsage::default();

        let err = SkillService::resolve_symlinks_in_dir(base, &symlinks, &limits, &mut usage)
            .expect_err("two 2 KiB copies exceed the 3 KiB limit");

        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_LARGE");
        assert!(base.join("first").join("blob.bin").is_file());
    }

    #[test]
    fn resolve_symlinks_in_dir_counts_materialized_entries() {
        let temp = tempdir().expect("tempdir");
        let base = temp.path();
        fs::create_dir_all(base.join("data")).expect("create data");
        for i in 0..3 {
            fs::write(base.join("data").join(format!("{i}.txt")), "").expect("write file");
        }
        let symlinks = vec![
            (base.join("first"), "data".to_string()),
            (base.join("second"), "data".to_string()),
        ];
        let limits = ExtractLimits {
            max_entries: 6,
            ..Default::default()
        };

        let err = SkillService::resolve_symlinks_in_dir(
            base,
            &symlinks,
            &limits,
            &mut ExtractUsage::default(),
        )
        .expect_err("empty files still count as entries");

        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_MANY_ENTRIES");
    }

    #[tokio::test]
    async fn collect_capped_accepts_exact_limit() {
        let stream = futures::stream::iter(vec![
            Ok::<_, reqwest::Error>(bytes::Bytes::from_static(b"abcd")),
            Ok(bytes::Bytes::from_static(b"efgh")),
        ]);

        let body = collect_capped(stream, Some(8), 8)
            .await
            .expect("8 bytes fit the 8 byte limit");
        assert_eq!(body, b"abcdefgh");
    }

    #[tokio::test]
    async fn collect_capped_rejects_stream_over_limit() {
        use futures::StreamExt;

        let stream = futures::stream::iter(vec![
            Ok(bytes::Bytes::from_static(b"abcd")),
            Ok(bytes::Bytes::from_static(b"efgh")),
        ])
        .chain(futures::stream::poll_fn(
            |_| -> std::task::Poll<Option<reqwest::Result<bytes::Bytes>>> {
                panic!("the stream must not be read past the chunk that exceeds the limit")
            },
        ));

        let err = collect_capped(stream, None, 6)
            .await
            .expect_err("8 bytes exceed the 6 byte limit");
        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_LARGE");
    }

    #[tokio::test]
    async fn collect_capped_rejects_content_length() {
        let stream = futures::stream::poll_fn(
            |_| -> std::task::Poll<Option<reqwest::Result<bytes::Bytes>>> {
                panic!("an oversized Content-Length must be rejected before reading")
            },
        );

        let err = collect_capped(stream, Some(9), 8)
            .await
            .expect_err("Content-Length above the limit");
        assert_eq!(skill_error_code(&err), "ARCHIVE_TOO_LARGE");
    }

    #[test]
    #[serial_test::serial]
    fn export_then_install_from_zip_roundtrip() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));
        let ssot = SkillService::get_ssot_dir().expect("ssot dir");

        write_skill(&ssot.join("alpha"), "Alpha");
        fs::create_dir_all(ssot.join("alpha/docs/deep")).expect("create nested dir");
        fs::write(ssot.join("alpha/docs/deep/notes.md"), "notes").expect("write nested file");
        write_skill(&ssot.join("beta"), "Beta");
        fs::write(ssot.join("beta/run.sh"), b"#!/bin/sh\necho hi\n").expect("write script");
        for dir in ["alpha", "beta"] {
            db.save_skill(&remote_skill(dir)).expect("save skill");
        }
        let before_alpha = snapshot_dir(&ssot.join("alpha"));
        let before_beta = snapshot_dir(&ssot.join("beta"));

        let out = home.path().join("export");
        fs::create_dir_all(&out).expect("create export dir");
        let dest = out.join("skills.zip");
        let directories = ["alpha", "BETA", "Alpha"].map(String::from);
        let count = SkillService::export_to_zip(&db, &directories, &dest).expect("export skills");
        assert_eq!(count, 2, "case-insensitive duplicates are exported once");
        assert_eq!(list_names(&out), vec!["skills.zip".to_string()]);

        for dir in ["alpha", "beta"] {
            fs::remove_dir_all(ssot.join(dir)).expect("remove ssot dir");
            db.delete_skill(&remote_skill(dir).id)
                .expect("delete skill row");
        }

        let installed = SkillService::install_from_zip(&db, &dest, &AppType::Claude)
            .expect("the exported ZIP must install again");
        let mut dirs: Vec<String> = installed.into_iter().map(|s| s.directory).collect();
        dirs.sort();
        assert_eq!(dirs, vec!["alpha".to_string(), "beta".to_string()]);
        assert_eq!(snapshot_dir(&ssot.join("alpha")), before_alpha);
        assert_eq!(snapshot_dir(&ssot.join("beta")), before_beta);
    }

    #[test]
    #[serial_test::serial]
    fn export_rejects_unknown_directory() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));
        let ssot = SkillService::get_ssot_dir().expect("ssot dir");
        write_skill(&ssot.join("alpha"), "Alpha");
        db.save_skill(&remote_skill("alpha")).expect("save skill");
        write_skill(&ssot.join("unmanaged"), "Unmanaged");
        fs::create_dir_all(ssot.join("broken")).expect("create broken dir");
        db.save_skill(&remote_skill("broken")).expect("save skill");

        let out = home.path().join("export");
        fs::create_dir_all(&out).expect("create export dir");
        let dest = out.join("skills.zip");
        for (directories, code) in [
            (vec!["alpha", "ghost"], "SKILL_NOT_FOUND"),
            (vec!["unmanaged"], "SKILL_NOT_FOUND"),
            (vec!["broken"], "SKILL_DIR_NOT_FOUND"),
        ] {
            let directories: Vec<String> = directories.into_iter().map(String::from).collect();
            let err = SkillService::export_to_zip(&db, &directories, &dest)
                .expect_err("the export must be rejected");
            assert_eq!(skill_error_code(&err), code, "{directories:?}");
        }
        SkillService::export_to_zip(&db, &[], &dest)
            .expect_err("an empty selection must be rejected");

        assert!(
            list_names(&out).is_empty(),
            "a rejected export must leave no file behind"
        );
    }

    #[test]
    #[serial_test::serial]
    fn export_rejects_traversal_name() {
        let home = tempdir().expect("tempdir");
        let _guard = override_test_home(home.path());
        let db = Arc::new(Database::memory().expect("memory db"));
        let ssot = SkillService::get_ssot_dir().expect("ssot dir");
        write_skill(&ssot.join("alpha"), "Alpha");
        db.save_skill(&remote_skill("alpha")).expect("save skill");

        let out = home.path().join("export");
        fs::create_dir_all(&out).expect("create export dir");
        let dest = out.join("skills.zip");
        for name in [
            "../x",
            "../skills/alpha",
            "alpha/..",
            "a/b",
            ".hidden",
            " alpha",
            "",
        ] {
            let err = SkillService::export_to_zip(&db, &[name.to_string()], &dest)
                .expect_err("an unsafe directory name must be rejected");
            assert_eq!(
                skill_error_code(&err),
                "INVALID_SKILL_DIRECTORY",
                "{name:?}"
            );
        }
        assert!(list_names(&out).is_empty());
    }

    #[test]
    fn archive_limit_errors_stop_branch_fallback() {
        assert!(is_archive_limit_error(&archive_too_large_error(
            MAX_SKILL_DOWNLOAD_BYTES
        )));
        assert!(is_archive_limit_error(&archive_too_many_entries_error(
            MAX_SKILL_ARCHIVE_ENTRIES
        )));
        assert!(!is_archive_limit_error(&anyhow!(format_skill_error(
            "DOWNLOAD_FAILED",
            &[("status", "404")],
            Some("http404"),
        ))));
        assert!(!is_archive_limit_error(&anyhow!("connection reset")));
    }
}

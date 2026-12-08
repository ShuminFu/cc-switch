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

/// GitHub owner/repo 名称允许的最大长度
const MAX_REPO_SEGMENT_LEN: usize = 100;
/// 分支名允许的最大字节数（与 git 的 refname 上限保持一致）
const MAX_REPO_BRANCH_LEN: usize = 255;

impl SkillRepo {
    /// 校验仓库标识，避免把 `#`、`?`、`..` 等字符拼进 GitHub 下载 URL。
    ///
    /// - `owner` / `name`：`^[A-Za-z0-9._-]{1,100}$`，且不能是 `.` 或 `..`
    ///   （允许前导 `.`/`_`，GitHub 上存在 `.github` 这类仓库）；
    /// - `branch`：允许为空或 `HEAD`（下载时视为默认分支），否则需满足 git refname 的常见约束。
    pub fn validate(&self) -> Result<()> {
        Self::validate_segment("owner", &self.owner)?;
        Self::validate_segment("name", &self.name)?;
        Self::validate_branch(&self.branch)
    }

    fn validate_segment(field: &str, value: &str) -> Result<()> {
        let valid_chars = value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        if value.is_empty()
            || value.len() > MAX_REPO_SEGMENT_LEN
            || !valid_chars
            || value == "."
            || value == ".."
        {
            return Err(anyhow!("Invalid skill repository {field}: {value:?}"));
        }
        Ok(())
    }

    fn validate_branch(branch: &str) -> Result<()> {
        if branch.is_empty() || branch.eq_ignore_ascii_case("HEAD") {
            return Ok(());
        }

        let has_forbidden_char = branch.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | '#' | '%')
        });
        if branch.len() > MAX_REPO_BRANCH_LEN
            || has_forbidden_char
            || branch.contains("..")
            || branch.contains("@{")
            || branch.contains("//")
            || branch.starts_with('-')
            || branch.starts_with('/')
            || branch.ends_with('/')
            || branch.ends_with('.')
            || branch.ends_with(".lock")
        {
            return Err(anyhow!("Invalid skill repository branch: {branch:?}"));
        }
        Ok(())
    }
}

/// 校验数据库中的 skill `directory` 是否为安全的单段目录名。
///
/// `skills` 表可能被 WebDAV/S3 同步下载或 SQL 导入覆盖，`directory` 会被拼接到
/// SSOT / 应用 skills 目录后执行复制、移动、递归删除，因此必须在使用前校验：
/// - trim 后非空；
/// - 不含 `/`、`\`、`\0`（跨平台显式检查，因为数据会在不同系统间同步）；
/// - 在当前平台上恰好是一个 `Component::Normal`（拒绝 `.`、`..`、前缀与根）；
/// - 不能只由 `.` 和空白组成：Windows 会去掉路径末段结尾的 `.` 与空格，
///   `...` 或 `. ` 拼接后实际指向 skills 根目录本身。
///
/// 与 `sanitize_install_name` 不同，这里允许前导 `.`，以兼容已有的隐藏目录名记录。
pub(crate) fn ensure_safe_skill_dir(directory: &str) -> Result<()> {
    let invalid = || anyhow!("Invalid skill directory name: {directory:?}");

    if directory
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .is_empty()
        || directory.contains(['/', '\\', '\0'])
    {
        return Err(invalid());
    }

    let mut components = Path::new(directory).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(name)), None) if name == std::ffi::OsStr::new(directory) => Ok(()),
        _ => Err(invalid()),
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

// ========== Skill 归档解压预算 ==========

/// 单个 skill 归档允许的最大条目数（与同步归档 `MAX_EXTRACT_ENTRIES` 一致）
const MAX_SKILL_ARCHIVE_ENTRIES: usize = 10_000;
/// 单个 skill 归档允许的最大字节数：下载体积与解压后总字节数（含 symlink 物化的复制）
/// 都受此上限约束（与 `MAX_SYNC_ARTIFACT_BYTES` 一致）
const MAX_SKILL_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
/// 归档内 symlink 目标文本的最大长度
const MAX_SKILL_SYMLINK_TARGET_BYTES: u64 = 4 * 1024;

/// 归档解压预算：限制条目数与写入磁盘的总字节数。
///
/// 解压出的普通文件、目录、symlink 条目以及 symlink 物化时复制的每个文件/目录都会计入同一预算，
/// 避免 zip bomb 或大量指向同一大目录的 symlink 把磁盘写满。
#[derive(Debug)]
struct ExtractBudget {
    remaining_entries: usize,
    remaining_bytes: u64,
    max_entries: usize,
    max_bytes: u64,
    /// 超出预算时附带的前端建议码
    suggestion: &'static str,
}

impl ExtractBudget {
    fn new(max_entries: usize, max_bytes: u64, suggestion: &'static str) -> Self {
        Self {
            remaining_entries: max_entries,
            remaining_bytes: max_bytes,
            max_entries,
            max_bytes,
            suggestion,
        }
    }

    /// 从 GitHub 下载的仓库归档
    fn for_repo_archive() -> Self {
        Self::new(
            MAX_SKILL_ARCHIVE_ENTRIES,
            MAX_SKILL_ARCHIVE_BYTES,
            "checkRepoUrl",
        )
    }

    /// 用户选择的本地 ZIP 文件
    fn for_local_zip() -> Self {
        Self::new(
            MAX_SKILL_ARCHIVE_ENTRIES,
            MAX_SKILL_ARCHIVE_BYTES,
            "checkZipContent",
        )
    }

    fn too_large(&self) -> anyhow::Error {
        anyhow::Error::new(ArchiveTooLarge {
            limit: format_byte_limit(self.max_bytes),
            max_entries: self.max_entries,
            suggestion: self.suggestion,
        })
    }

    fn charge_entries(&mut self, count: usize) -> Result<()> {
        match self.remaining_entries.checked_sub(count) {
            Some(rest) => {
                self.remaining_entries = rest;
                Ok(())
            }
            None => Err(self.too_large()),
        }
    }

    fn charge_bytes(&mut self, bytes: u64) -> Result<()> {
        match self.remaining_bytes.checked_sub(bytes) {
            Some(rest) => {
                self.remaining_bytes = rest;
                Ok(())
            }
            None => Err(self.too_large()),
        }
    }
}

/// 归档超出解压预算（条目数或字节数）。
///
/// `Display` 输出结构化的 `ARCHIVE_TOO_LARGE` 错误 JSON，前端据此展示本地化提示；
/// 独立类型便于 `download_repo` 识别后停止尝试其他分支。
#[derive(Debug)]
struct ArchiveTooLarge {
    limit: String,
    max_entries: usize,
    suggestion: &'static str,
}

impl std::fmt::Display for ArchiveTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&format_skill_error(
            "ARCHIVE_TOO_LARGE",
            &[
                ("limit", &self.limit),
                ("maxEntries", &self.max_entries.to_string()),
            ],
            Some(self.suggestion),
        ))
    }
}

impl std::error::Error for ArchiveTooLarge {}

/// 应用目录中不属于 CC Switch 的条目在被替换或删除前备份失败，条目已保持原样。
///
/// `Display` 输出结构化的 `APP_ENTRY_BACKUP_FAILED` 错误 JSON，前端据此展示本地化提示；
/// 独立类型便于 `sync_to_app` 识别后只记录警告、继续同步其余 skill。
#[derive(Debug)]
struct AppEntryBackupFailed {
    path: String,
    reason: String,
}

impl std::fmt::Display for AppEntryBackupFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&format_skill_error(
            "APP_ENTRY_BACKUP_FAILED",
            &[("path", &self.path), ("error", &self.reason)],
            Some("checkPermission"),
        ))
    }
}

impl std::error::Error for AppEntryBackupFailed {}

impl AppEntryBackupFailed {
    /// 纯文本描述（与前端 `skills.error.appEntryBackupFailed` 的英文文案一致）
    fn plain_message(&self) -> String {
        format!(
            "'{}' is not a copy managed by CC Switch and could not be backed up, so it was left unchanged: {}",
            self.path, self.reason
        )
    }
}

fn format_byte_limit(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB && bytes.is_multiple_of(MIB) {
        format!("{} MB", bytes / MIB)
    } else if bytes >= 1024 && bytes.is_multiple_of(1024) {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

/// 将 `enclosed_name()` 返回的路径规范化为仅包含 `Normal` 组件的相对路径。
///
/// `enclosed_name()` 允许 `a/../b` 这类不越界的 `..`，但剥离根目录后（`../b`）就会越界，
/// 因此这里直接拒绝任何 `..`/根/前缀组件，并丢弃 `.`。
fn normalize_archive_entry_path(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => normalized.push(name),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(normalized)
}

/// 删除目录下的全部条目但保留目录本身（失败只记录警告）。
fn clear_dir_contents(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // file_type() 不跟随符号链接：链接本身按文件删除，不会删到链接目标
        let result = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => fs::remove_dir_all(&path),
            _ => fs::remove_file(&path),
        };
        if let Err(e) = result {
            log::warn!("清理临时目录条目失败 {}: {e}", path.display());
        }
    }
}

/// 已下载并解压到临时目录的仓库归档。
///
/// 临时目录由 guard 持有，丢弃时自动删除：调用方只需持有到不再读取为止，
/// 超时丢弃 future、`?` 提前返回或 panic 都不会泄漏临时目录。
struct DownloadedRepo {
    tmp: tempfile::TempDir,
    /// 实际下载成功的分支（可能因回退而不同于请求的分支）
    branch: String,
}

impl DownloadedRepo {
    /// 解压后的仓库根目录（已剥离 GitHub 归档的 `<repo>-<branch>/` 前缀）
    fn root(&self) -> &Path {
        self.tmp.path()
    }
}

/// 在阻塞线程池中执行 skill 的文件系统重活（解压、复制、扫描、哈希），避免占用 tokio 工作线程或主线程。
///
/// 闭包返回的错误原样透传（`downcast_ref` 仍然有效）；闭包 panic 时映射为错误。
/// 外层 future 被丢弃时闭包不会被取消，而是在后台跑完，其输出随后由运行时丢弃。
pub(crate) async fn run_skill_blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    match tauri::async_runtime::spawn_blocking(f).await {
        Ok(result) => result,
        Err(err) => Err(anyhow!("Skill background task failed: {err}")),
    }
}

/// 在阻塞线程池中以 `tmp` 为工作目录执行 `work`，并把临时目录 guard 连同结果一起交回。
///
/// guard 被移入闭包而不是留在调用方：外层 future 在闭包运行期间被丢弃（例如 `download_repo`
/// 外层的 60 秒超时在解压途中触发，调用方返回 `DOWNLOAD_TIMEOUT`）时，闭包仍会在后台跑完，
/// 随后运行时丢弃它的输出（含 guard），临时目录随之删除。若 guard 留在调用方，超时会先删除目录，
/// 而仍在写入的解压器又会用 `create_dir_all` 把目录重建出来，留下无人清理的残留。
async fn run_in_temp_dir_blocking<T, F>(
    tmp: tempfile::TempDir,
    work: F,
) -> Result<(tempfile::TempDir, Result<T>)>
where
    T: Send + 'static,
    F: FnOnce(&Path) -> Result<T> + Send + 'static,
{
    run_skill_blocking(move || {
        let result = work(tmp.path());
        Ok((tmp, result))
    })
    .await
}

/// `install` 第一阶段（阻塞线程）的结论
enum InstallPlan {
    /// 同一仓库的同名 skill 已安装：已为当前应用启用并写库，直接返回
    AlreadyInstalled(InstalledSkill),
    /// 新安装：目标位置（及是否需要下载）
    Fresh(InstallTarget),
}

/// 新安装的目标位置
struct InstallTarget {
    /// SSOT 中的安装目录名（来源路径的最后一段）
    install_name: String,
    /// 仓库内的来源相对路径（已校验）
    source_rel: PathBuf,
    /// SSOT 中的目标目录
    dest: PathBuf,
    /// 目标目录尚不存在，需要下载仓库
    needs_download: bool,
}

/// 复制模式下写入应用目录副本中的隐藏标记文件，内容为副本写入时的 `compute_dir_hash`。
///
/// 以 `.` 开头：`compute_dir_hash`、目录扫描与 skills.zip 打包都会忽略它。
const COPY_MARKER_FILE: &str = ".cc-switch-copy";

/// 应用 skills 目录中与托管 skill 同名的条目的归属。
///
/// 删除或替换应用目录条目前先分类：只有可证明属于 CC Switch 的条目才能直接删除，
/// 其余条目可能是用户手写或编辑过的内容。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppEntry {
    /// 条目不存在
    Missing,
    /// 指向 SSOT 内的符号链接
    SsotLink,
    /// 其他符号链接（删除链接本身不会丢失数据）
    OtherLink,
    /// CC Switch 复制出且未被修改的副本：哈希等于其标记中的哈希，
    /// 或（无标记的旧版副本）等于 SSOT 中该 skill 的哈希
    OwnedCopy,
    /// 其他一切：编辑过的副本、用户手写的目录、普通文件、无法计算哈希的条目
    Foreign,
}

/// 生成暂存/替换用兄弟目录的唯一后缀：`<pid>-<纳秒时间戳>-<进程内序号>`。
fn swap_nonce() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}-{nanos}-{seq}", std::process::id())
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

/// 同步恢复中途崩溃的善后：SSOT 缺失或为空、且恰好存在一个旧 SSOT 备份兄弟目录
/// （`<name>.bak-<nonce>`，或旧版本使用的 `<name>.bak`）时，把备份重命名回 SSOT。
///
/// 存在多个候选备份时无法判断哪个是正确的，只记录警告；任何情况下都不会自动删除备份。
/// 由当前进程创建的备份（nonce 以当前 pid 开头）可能属于正在进行的换入，不参与恢复。
fn recover_interrupted_ssot_swap(dir: &Path) {
    let missing_or_empty = match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    };
    if !missing_or_empty {
        return;
    }

    let (Some(parent), Some(name)) = (dir.parent(), dir.file_name().and_then(|n| n.to_str()))
    else {
        return;
    };
    let Ok(siblings) = fs::read_dir(parent) else {
        return;
    };

    let legacy_name = format!("{name}.bak");
    let prefix = format!("{name}.bak-");
    let own_nonce_prefix = format!("{}-", std::process::id());
    let incoming_prefix = format!(".{name}.incoming-");
    let mut leftover_incoming: Vec<PathBuf> = Vec::new();
    let candidates: Vec<PathBuf> = siblings
        .flatten()
        .filter(|entry| {
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.starts_with(&incoming_prefix) {
                leftover_incoming.push(entry.path());
                return false;
            }
            let is_backup = file_name == legacy_name.as_str()
                || file_name
                    .strip_prefix(&prefix)
                    .is_some_and(|nonce| !nonce.starts_with(&own_nonce_prefix));
            is_backup && entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
        })
        .map(|entry| entry.path())
        .collect();
    if !candidates.is_empty() && !leftover_incoming.is_empty() {
        log::warn!(
            "发现未完成的 Skills 同步临时目录（可能包含本地保留的条目，请手动检查）: {}",
            leftover_incoming
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    match candidates.as_slice() {
        [] => {}
        [backup] => {
            if dir.exists() {
                if let Err(e) = fs::remove_dir(dir) {
                    log::warn!("无法移除空的 Skills SSOT 目录 {}: {e}", dir.display());
                    return;
                }
            }
            match fs::rename(backup, dir) {
                Ok(()) => log::warn!(
                    "检测到中断的 Skills 同步恢复，已从 {} 恢复 SSOT 目录 {}",
                    backup.display(),
                    dir.display()
                ),
                Err(e) => log::warn!("从 {} 恢复 Skills SSOT 目录失败: {e}", backup.display()),
            }
        }
        _ => log::warn!(
            "Skills SSOT 目录 {} 为空，但存在多个备份目录，无法自动恢复，请手动处理: {}",
            dir.display(),
            candidates
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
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
        // 必须在 create_dir_all 之前：否则崩溃后任何调用方（包括自动上传打包）都会看到并上传空 SSOT
        recover_interrupted_ssot_swap(&dir);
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
    ///
    /// 只有网络下载在异步上下文中进行；校验、复制、哈希、写库与应用目录同步都在阻塞线程池中执行。
    pub async fn install(
        &self,
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
    ) -> Result<InstalledSkill> {
        let plan = {
            let db = Arc::clone(db);
            let skill = skill.clone();
            let current_app = current_app.clone();
            run_skill_blocking(move || Self::prepare_install(&db, &skill, &current_app)).await?
        };
        let target = match plan {
            InstallPlan::AlreadyInstalled(updated) => return Ok(updated),
            InstallPlan::Fresh(target) => target,
        };

        // 如果已存在则跳过下载
        let downloaded = if target.needs_download {
            let repo = SkillRepo {
                owner: skill.repo_owner.clone(),
                name: skill.repo_name.clone(),
                branch: skill.repo_branch.clone(),
                enabled: true,
            };

            // 下载仓库（临时目录由 `downloaded` 持有，任何返回路径都会删除它）
            let downloaded = timeout(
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
            Some(downloaded)
        } else {
            None
        };

        let db = Arc::clone(db);
        let skill = skill.clone();
        let current_app = current_app.clone();
        run_skill_blocking(move || {
            Self::finish_install(&db, &skill, &current_app, target, downloaded)
        })
        .await
    }

    /// `install` 第一阶段：校验目录名，处理同名的已安装记录，确定 SSOT 目标位置。
    fn prepare_install(
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
    ) -> Result<InstallPlan> {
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
                    // 与 toggle_app 一致：先同步再写库。应用目录中的外来条目备份失败时
                    // 返回错误，数据库中的启用状态保持不变
                    let mut updated = existing.clone();
                    updated.apps.set_enabled_for(current_app, true);
                    Self::sync_to_app_dir(&updated, current_app)?;
                    db.save_skill(&updated)?;
                    log::info!(
                        "Skill {} 已存在，更新 {:?} 启用状态",
                        updated.name,
                        current_app
                    );
                    return Ok(InstallPlan::AlreadyInstalled(updated));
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
        let needs_download = !dest.exists();
        Ok(InstallPlan::Fresh(InstallTarget {
            install_name,
            source_rel,
            dest,
            needs_download,
        }))
    }

    /// `install` 下载之后的阶段：复制到 SSOT、计算哈希、写库并同步到当前应用目录。
    ///
    /// `downloaded` 在此处（阻塞线程中）用完即丢弃，删除临时目录的开销也不落在异步工作线程上。
    fn finish_install(
        db: &Arc<Database>,
        skill: &DiscoverableSkill,
        current_app: &AppType,
        target: InstallTarget,
        downloaded: Option<DownloadedRepo>,
    ) -> Result<InstalledSkill> {
        let InstallTarget {
            install_name,
            source_rel,
            dest,
            ..
        } = target;
        let mut repo_branch = skill.repo_branch.clone();

        if let Some(downloaded) = downloaded {
            repo_branch = downloaded.branch.clone();
            let temp_dir = downloaded.root();

            // 复制到 SSOT
            let source =
                Self::resolve_skill_source_dir(temp_dir, &skill.directory).ok_or_else(|| {
                    let missing = temp_dir.join(&source_rel).display().to_string();
                    anyhow!(format_skill_error(
                        "SKILL_DIR_NOT_FOUND",
                        &[("path", &missing)],
                        Some("checkRepoUrl"),
                    ))
                })?;

            let canonical_temp = temp_dir
                .canonicalize()
                .unwrap_or_else(|_| temp_dir.to_path_buf());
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

            // 先复制到兄弟临时目录再换入：复制失败不会留下半成品 SSOT 目录
            // （否则下次安装会因 `dest.exists()` 跳过下载并登记残缺的 skill）
            Self::stage_and_swap_dir(&canonical_source, &dest)?;
            drop(downloaded);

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
        Self::sync_to_app_dir(&installed_skill, current_app)?;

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

        // 必须在备份之前校验：否则穿越路径的目标会先被复制进 skill-backups/
        ensure_safe_skill_dir(&skill.directory)?;

        let backup_path =
            Self::create_uninstall_backup(&skill)?.map(|path| path.to_string_lossy().to_string());

        // 从所有应用目录删除。必须在删除 SSOT 之前：无标记的旧版副本要与 SSOT 比较哈希才能认定归属。
        // 未启用该 skill 的应用只删除可证明属于 CC Switch 的条目，用户自己的同名目录原样保留。
        for app in AppType::all() {
            if let Err(e) = Self::remove_from_app(&skill, &app) {
                log::warn!("从 {app:?} 删除 Skill {} 失败: {e:#}", skill.directory);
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
    /// 每组的扫描与哈希计算在阻塞线程池中进行。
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

        let ssot_dir = run_skill_blocking(Self::get_ssot_dir).await?;

        for ((owner, name, branch), group_skills) in repo_groups {
            let repo = SkillRepo {
                owner,
                name,
                branch,
                enabled: true,
            };

            // 下载仓库 ZIP（临时目录随 `downloaded` 在本组检查结束时删除）
            let downloaded = match timeout(
                std::time::Duration::from_secs(60),
                self.download_repo(&repo),
            )
            .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(e)) => {
                    log::warn!("检查更新时下载 {}/{} 失败: {e}", repo.owner, repo.name);
                    continue;
                }
                Err(_) => {
                    log::warn!("检查更新时下载 {}/{} 超时", repo.owner, repo.name);
                    continue;
                }
            };

            let label = format!("{}/{}", repo.owner, repo.name);
            let db = Arc::clone(db);
            let ssot_dir = ssot_dir.clone();
            match run_skill_blocking(move || {
                Ok(Self::check_group_updates(
                    &db,
                    &ssot_dir,
                    &repo,
                    &group_skills,
                    downloaded,
                ))
            })
            .await
            {
                Ok(group_updates) => updates.extend(group_updates),
                Err(e) => log::warn!("检查更新时处理 {label} 失败: {e}"),
            }
        }

        Ok(updates)
    }

    /// 对比一个仓库分组中各 Skill 的本地与远程哈希（阻塞操作：扫描仓库并逐个计算目录哈希）。
    fn check_group_updates(
        db: &Arc<Database>,
        ssot_dir: &Path,
        repo: &SkillRepo,
        group_skills: &[InstalledSkill],
        downloaded: DownloadedRepo,
    ) -> Vec<SkillUpdateInfo> {
        let mut updates = Vec::new();
        let temp_dir = downloaded.root();

        // 扫描仓库中的所有 Skill 目录
        let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
        let _ = Self::scan_dir_recursive(temp_dir, temp_dir, repo, &mut remote_skills);

        for skill in group_skills {
            // 在远程仓库中找到匹配的 Skill 目录
            let remote_match = remote_skills.iter().find(|rs| {
                // 匹配方式：安装名称的最后一段
                let remote_install_name = rs.directory.rsplit('/').next().unwrap_or(&rs.directory);
                remote_install_name.eq_ignore_ascii_case(&skill.directory)
            });

            let remote_skill_dir = match remote_match {
                Some(rs) => match Self::resolve_skill_source_dir(temp_dir, &rs.directory) {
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

        updates
    }

    /// 更新单个 Skill（重新下载并替换本地文件）
    ///
    /// 下载之后的扫描、备份、换入、哈希、写库与应用目录同步都在阻塞线程池中执行。
    pub async fn update_skill(&self, db: &Arc<Database>, skill_id: &str) -> Result<InstalledSkill> {
        let skill = db
            .get_installed_skill(skill_id)?
            .ok_or_else(|| anyhow!("Skill not found: {skill_id}"))?;
        ensure_safe_skill_dir(&skill.directory)?;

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
            owner,
            name,
            branch,
            enabled: true,
        };

        // 下载仓库（临时目录由 `downloaded` 持有，任何返回路径都会删除它）
        let downloaded = timeout(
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

        let db = Arc::clone(db);
        run_skill_blocking(move || Self::apply_downloaded_update(&db, &skill, &repo, downloaded))
            .await
    }

    /// `update_skill` 下载之后的阶段：在仓库中定位 Skill，备份并换入 SSOT，更新记录并同步到已启用的应用。
    fn apply_downloaded_update(
        db: &Arc<Database>,
        skill: &InstalledSkill,
        repo: &SkillRepo,
        downloaded: DownloadedRepo,
    ) -> Result<InstalledSkill> {
        let ssot_dir = Self::get_ssot_dir()?;
        let used_branch = downloaded.branch.clone();
        let temp_dir = downloaded.root();

        // 在解压的仓库中查找 Skill 源目录
        let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
        let _ = Self::scan_dir_recursive(temp_dir, temp_dir, repo, &mut remote_skills);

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

        let source =
            Self::resolve_skill_source_dir(temp_dir, &remote_match.directory).ok_or_else(|| {
                let missing = temp_dir.join(&remote_match.directory).display().to_string();
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &missing)],
                    Some("checkRepoUrl"),
                ))
            })?;

        // 换入前记下旧内容的哈希：没有复制标记的旧版应用副本只能与旧内容比较来判断归属，
        // 换入后再与 SSOT 比较会把未修改的旧版副本误判为用户自己的目录并备份
        let dest = ssot_dir.join(&skill.directory);
        let previous_ssot_hash = Self::compute_dir_hash(&dest).ok();

        // 备份旧文件后换入新文件；备份失败时中止，SSOT 保持原样
        Self::replace_installed_skill_dir(skill, &source, &dest)?;
        drop(downloaded);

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
            &repo.owner,
            &repo.name,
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
            if let Err(e) =
                Self::sync_to_app_dir_with(&updated_skill, &app, previous_ssot_hash.as_deref())
            {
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
            if let Err(e) = ensure_safe_skill_dir(&skill.directory) {
                log::warn!("跳过迁移非法 skill 记录 {}: {e}", skill.id);
                result.errors.push(format!("{}: {e}", skill.directory));
                continue;
            }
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
                Err(_) => match Self::stage_and_swap_dir(&src, &dst) {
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
        ensure_safe_skill_dir(&metadata.skill.directory)?;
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

        // 先暂存再换入：复制失败不会留下阻止下次恢复的半成品目录
        Self::stage_and_swap_dir(&backup_skill_dir, &restore_path)?;

        // 重新计算内容哈希
        restored_skill.content_hash = Self::compute_dir_hash(&restore_path).ok();

        if let Err(err) = db.save_skill(&restored_skill) {
            let _ = fs::remove_dir_all(&restore_path);
            return Err(err.into());
        }

        if !restored_skill.apps.is_empty() {
            if let Err(err) = Self::sync_to_app_dir(&restored_skill, current_app) {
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
        ensure_safe_skill_dir(&skill.directory)?;

        // 同步文件（按切换前的启用状态判断应用目录中同名条目的归属）
        // 不属于 CC Switch 的同名条目先备份；备份失败时条目与数据库均保持不变
        if enabled {
            Self::sync_to_app_dir(&skill, app)?;
        } else {
            Self::remove_from_app(&skill, app)?;
        }

        // 更新状态
        skill.apps.set_enabled_for(app, enabled);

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

            // 复制到 SSOT（先暂存再换入，复制失败不会留下半成品目录）
            let dest = ssot_dir.join(&dir_name);
            if !dest.exists() {
                Self::stage_and_swap_dir(&source, &dest)?;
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

    /// 把 Skill 服务返回的错误渲染为纯文本，供直接展示、不经过前端 `skillErrorParser`
    /// 本地化的场景使用（例如 profile 应用的警告）。
    ///
    /// [`AppEntryBackupFailed`] 输出路径与原因而不是结构化 JSON；其他错误同 `to_string()`。
    pub(crate) fn plain_error_message(err: &anyhow::Error) -> String {
        match err.downcast_ref::<AppEntryBackupFailed>() {
            Some(failed) => failed.plain_message(),
            None => err.to_string(),
        }
    }

    /// 同步 Skill 到应用目录（使用 symlink 或 copy）
    ///
    /// 根据配置和平台选择最佳同步方式：
    /// - Auto: 优先尝试 symlink，失败时回退到 copy（应用目录中已有未修改的副本时继续用 copy）
    /// - Symlink: 仅使用 symlink
    /// - Copy: 仅使用文件复制（副本中写入复制标记）
    ///
    /// 应用目录中已有的同名条目若不属于 CC Switch（用户手写或编辑过的目录），
    /// 先备份到 `skill-backups/` 再替换；备份失败时条目保持原样并返回 [`AppEntryBackupFailed`]。
    pub fn sync_to_app_dir(skill: &InstalledSkill, app: &AppType) -> Result<()> {
        Self::sync_to_app_dir_with(skill, app, None)
    }

    /// 同 [`Self::sync_to_app_dir`]；`previous_ssot_hash` 见 [`Self::classify_app_entry_with`]。
    fn sync_to_app_dir_with(
        skill: &InstalledSkill,
        app: &AppType,
        previous_ssot_hash: Option<&str>,
    ) -> Result<()> {
        let directory = skill.directory.as_str();
        ensure_safe_skill_dir(directory)?;
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(());
        }

        let ssot_dir = Self::get_ssot_dir()?;
        let source = ssot_dir.join(directory);

        Self::validate_sync_source_dir(&source, directory)?;

        let app_dir = Self::get_app_skills_dir(app)?;
        fs::create_dir_all(&app_dir)?;

        let dest = app_dir.join(directory);

        let entry = Self::classify_app_entry_with(&dest, &ssot_dir, &source, previous_ssot_hash);
        if entry == AppEntry::Foreign {
            Self::backup_foreign_entry(skill, &dest)?;
        }

        let sync_method = Self::get_sync_method();

        match sync_method {
            SyncMethod::Auto => {
                // 未修改的副本说明此前是复制同步（例如 symlink 不可用时的回退），继续用复制
                if entry == AppEntry::OwnedCopy {
                    Self::replace_dest_with_copy(&source, &dest, directory)?;
                    log::debug!("Skill {directory} 已通过复制同步到 {app:?}");
                    return Ok(());
                }

                // 链接以及已备份的外来条目
                if dest.exists() || Self::is_symlink(&dest) {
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
    pub fn copy_to_app(skill: &InstalledSkill, app: &AppType) -> Result<()> {
        Self::sync_to_app_dir(skill, app)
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

    /// 用 SSOT 中的 skill 目录替换应用目录中的 `dest`（复制模式）。
    ///
    /// 源目录必须包含 `SKILL.md`，避免用空目录覆盖应用中的现有 skill。
    /// 换入前在暂存副本中写入复制标记，之后可据此判断该副本是否被用户修改过。
    fn replace_dest_with_copy(source: &Path, dest: &Path, directory: &str) -> Result<()> {
        Self::validate_sync_source_dir(source, directory)?;
        Self::stage_and_swap_dir_with(source, dest, Self::write_copy_marker)
    }

    /// 在暂存的副本中写入复制标记 [`COPY_MARKER_FILE`]，内容为副本的 `compute_dir_hash`。
    ///
    /// 总是覆盖：源目录可能自带旧标记（例如从带标记的应用副本导入的 SSOT 目录）。
    /// 哈希取自暂存副本本身（与源目录内容相同，且不受复制期间源目录变化影响）。
    fn write_copy_marker(staged: &Path) -> Result<()> {
        let marker = staged.join(COPY_MARKER_FILE);
        if marker.exists() || Self::is_symlink(&marker) {
            Self::remove_path(&marker)?;
        }
        let hash = Self::compute_dir_hash(staged)?;
        fs::write(&marker, hash).with_context(|| format!("写入复制标记失败: {}", marker.display()))
    }

    /// 以“先暂存、再换入”的方式用 `source` 的副本替换 `dest`（`dest` 可以不存在）。
    ///
    /// 1. 复制到兄弟目录 `.<name>.tmp-<pid>-<nonce>`；复制失败时删除暂存目录，`dest` 不受影响；
    /// 2. `dest` 存在时先重命名为 `.<name>.old-<pid>-<nonce>`；
    /// 3. 把暂存目录重命名为 `dest`；失败时把旧目录改回原名并删除暂存目录；
    /// 4. 删除旧目录。
    ///
    /// 不要求源目录包含 `SKILL.md`。崩溃可能留下 `.tmp-*`/`.old-*` 兄弟目录，
    /// 它们以 `.` 开头，扫描、应用同步与同步归档都会跳过。
    fn stage_and_swap_dir(source: &Path, dest: &Path) -> Result<()> {
        Self::stage_and_swap_dir_with(source, dest, |_| Ok(()))
    }

    /// 同 [`Self::stage_and_swap_dir`]，并在复制完成、换入之前对暂存目录执行 `prepare`
    /// （失败时与复制失败一样删除暂存目录，`dest` 不受影响）。
    fn stage_and_swap_dir_with(
        source: &Path,
        dest: &Path,
        prepare: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let parent = dest
            .parent()
            .ok_or_else(|| anyhow!("Invalid skill destination: {}", dest.display()))?;
        let name = dest
            .file_name()
            .map(|n| Self::sanitize_backup_segment(&n.to_string_lossy()))
            .ok_or_else(|| anyhow!("Invalid skill destination: {}", dest.display()))?;
        fs::create_dir_all(parent)?;

        let nonce = swap_nonce();
        let tmp = parent.join(format!(".{name}.tmp-{nonce}"));
        if tmp.exists() || Self::is_symlink(&tmp) {
            Self::remove_path(&tmp)?;
        }

        // 以下错误都把原因写进信息本身：命令层用 `to_string()` 把错误交给前端，只保留最外层信息
        if let Err(err) = Self::copy_dir_recursive(source, &tmp).and_then(|()| prepare(&tmp)) {
            let _ = Self::remove_path(&tmp);
            return Err(anyhow!(
                "复制 Skill 目录失败: {} -> {}: {err:#}",
                source.display(),
                dest.display()
            ));
        }

        let old = if dest.exists() || Self::is_symlink(dest) {
            let old = parent.join(format!(".{name}.old-{nonce}"));
            if let Err(err) = fs::rename(dest, &old) {
                let _ = Self::remove_path(&tmp);
                return Err(anyhow!("移开旧 Skill 目录失败: {}: {err}", dest.display()));
            }
            Some(old)
        } else {
            None
        };

        if let Err(err) = fs::rename(&tmp, dest) {
            if let Some(old) = &old {
                if let Err(restore_err) = fs::rename(old, dest) {
                    // 旧内容仍完整保留在隐藏的 `.old-*` 目录中，只是需要手动改回原名
                    log::error!(
                        "替换失败后恢复旧 Skill 目录失败，旧内容保留在 {}: {restore_err}",
                        old.display()
                    );
                }
            }
            let _ = Self::remove_path(&tmp);
            return Err(anyhow!(
                "替换 Skill 目录失败: {} -> {}: {err}",
                source.display(),
                dest.display()
            ));
        }

        if let Some(old) = old {
            if let Err(err) = Self::remove_path(&old) {
                log::warn!("删除被替换的旧 Skill 目录失败 {}: {err}", old.display());
            }
        }

        Ok(())
    }

    /// 用 `source` 替换已安装 skill 的 SSOT 目录 `dest`：先备份当前内容，再暂存并换入。
    ///
    /// 备份失败时直接返回错误，`dest` 保持原样；没有可备份的目录（`Ok(None)`）时照常替换。
    fn replace_installed_skill_dir(
        skill: &InstalledSkill,
        source: &Path,
        dest: &Path,
    ) -> Result<()> {
        // 原因写进信息本身：命令层用 `to_string()` 把错误交给前端，只保留最外层信息
        Self::create_uninstall_backup(skill)
            .map_err(|e| anyhow!("更新前备份 Skill {} 失败: {e:#}", skill.directory))?;
        Self::stage_and_swap_dir(source, dest)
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

    /// 对应用目录中与托管 skill 同名的条目分类，见 [`AppEntry`]。
    ///
    /// `ssot_skill_dir` 用于判断无标记的旧版副本；读取元数据或计算哈希失败时一律视为 `Foreign`。
    fn classify_app_entry(path: &Path, ssot_dir: &Path, ssot_skill_dir: &Path) -> AppEntry {
        Self::classify_app_entry_with(path, ssot_dir, ssot_skill_dir, None)
    }

    /// 同 [`Self::classify_app_entry`]。`previous_ssot_hash` 是更新换入新内容之前 SSOT 的哈希：
    /// 无标记的旧版副本与它一致时同样属于我们（更新先换入 SSOT，之后才同步应用目录）。
    /// 有标记的副本只与自身标记比较，不受影响。
    fn classify_app_entry_with(
        path: &Path,
        ssot_dir: &Path,
        ssot_skill_dir: &Path,
        previous_ssot_hash: Option<&str>,
    ) -> AppEntry {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return AppEntry::Missing,
            Err(e) => {
                log::warn!("读取应用 Skill 条目失败 {}: {e}", path.display());
                return AppEntry::Foreign;
            }
        };

        if metadata.file_type().is_symlink() {
            return if Self::is_symlink_to_ssot(path, ssot_dir) {
                AppEntry::SsotLink
            } else {
                AppEntry::OtherLink
            };
        }
        if !metadata.is_dir() {
            return AppEntry::Foreign;
        }

        let actual = match Self::compute_dir_hash(path) {
            Ok(hash) => hash,
            Err(e) => {
                log::debug!("计算应用 Skill 条目哈希失败 {}: {e:#}", path.display());
                return AppEntry::Foreign;
            }
        };
        let expected = match Self::read_copy_marker(path) {
            Ok(Some(hash)) => hash,
            // 无标记的旧版副本：只有与 SSOT 内容（或更新前的 SSOT 内容）一致时才认定为我们的副本
            Ok(None) => {
                if previous_ssot_hash == Some(actual.as_str()) {
                    return AppEntry::OwnedCopy;
                }
                match Self::compute_dir_hash(ssot_skill_dir) {
                    Ok(hash) => hash,
                    Err(_) => return AppEntry::Foreign,
                }
            }
            Err(e) => {
                log::warn!("读取复制标记失败 {}: {e:#}", path.display());
                return AppEntry::Foreign;
            }
        };

        if actual == expected {
            AppEntry::OwnedCopy
        } else {
            AppEntry::Foreign
        }
    }

    /// 读取副本中的复制标记（标记文件不存在时返回 `Ok(None)`）
    fn read_copy_marker(dir: &Path) -> Result<Option<String>> {
        let marker = dir.join(COPY_MARKER_FILE);
        match fs::read_to_string(&marker) {
            Ok(content) => Ok(Some(content.trim().to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => {
                Err(anyhow::Error::new(e).context(format!("failed to read {}", marker.display())))
            }
        }
    }

    /// 从应用目录删除托管 skill 的同名条目。
    ///
    /// 按 skill 当前是否对该应用启用决定规则：
    /// - 未启用：该位置不是我们放置的，只删除指向 SSOT 的链接和未修改的副本；
    ///   其他链接与不属于 CC Switch 的目录/文件原样保留并记录警告；
    /// - 已启用：链接与未修改的副本照常删除；不属于 CC Switch 的条目（例如编辑过的副本）
    ///   先备份到 `skill-backups/` 再删除，备份失败时保持原样并返回 [`AppEntryBackupFailed`]。
    pub fn remove_from_app(skill: &InstalledSkill, app: &AppType) -> Result<()> {
        let directory = skill.directory.as_str();
        ensure_safe_skill_dir(directory)?;
        if matches!(app, AppType::ClaudeDesktop) {
            return Ok(());
        }

        let app_dir = Self::get_app_skills_dir(app)?;
        let skill_path = app_dir.join(directory);
        let ssot_dir = Self::get_ssot_dir()?;
        let ssot_skill_dir = ssot_dir.join(directory);

        if skill.apps.is_enabled_for(app) {
            match Self::classify_app_entry(&skill_path, &ssot_dir, &ssot_skill_dir) {
                AppEntry::Missing => return Ok(()),
                AppEntry::Foreign => {
                    Self::backup_foreign_entry(skill, &skill_path)?;
                }
                AppEntry::SsotLink | AppEntry::OtherLink | AppEntry::OwnedCopy => {}
            }
            Self::remove_path(&skill_path)?;
            log::debug!("Skill {directory} 已从 {app:?} 删除");
            return Ok(());
        }

        if Self::remove_owned_entry(&skill_path, &ssot_dir, &ssot_skill_dir)? {
            log::debug!("Skill {directory} 已从 {app:?} 删除");
        }
        Ok(())
    }

    /// 删除未启用该 skill 的应用目录中的同名条目，但仅限可证明属于 CC Switch 的条目
    /// （指向 SSOT 的链接、未修改的副本）。返回是否删除了条目。
    fn remove_owned_entry(path: &Path, ssot_dir: &Path, ssot_skill_dir: &Path) -> Result<bool> {
        match Self::classify_app_entry(path, ssot_dir, ssot_skill_dir) {
            AppEntry::Missing => Ok(false),
            AppEntry::SsotLink | AppEntry::OwnedCopy => {
                Self::remove_path(path)?;
                Ok(true)
            }
            kind @ (AppEntry::OtherLink | AppEntry::Foreign) => {
                log::warn!(
                    "保留不属于 CC Switch 的同名 Skill 条目（该 skill 未对此应用启用）: {} ({kind:?})",
                    path.display()
                );
                Ok(false)
            }
        }
    }

    /// 同步所有已启用的 Skills 到指定应用
    pub fn sync_to_app(db: &Arc<Database>, app: &AppType) -> Result<()> {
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

        if app_dir.exists() {
            for entry in fs::read_dir(&app_dir)? {
                let entry = entry?;
                let path = entry.path();
                let dir_name = entry.file_name().to_string_lossy().to_string();

                if dir_name.starts_with('.') {
                    continue;
                }

                if let Some(skill) = indexed_skills.get(&dir_name.to_lowercase()) {
                    if !skill.apps.is_enabled_for(app) {
                        // 只删除可证明属于 CC Switch 的条目：同名目录可能是用户自己的 skill
                        let ssot_skill_dir = ssot_dir.join(&skill.directory);
                        Self::remove_owned_entry(&path, &ssot_dir, &ssot_skill_dir)?;
                    }
                    continue;
                }

                if Self::is_symlink_to_ssot(&path, &ssot_dir) {
                    Self::remove_path(&path)?;
                }
            }
        }

        for skill in skills.values() {
            if !skill.apps.is_enabled_for(app) {
                continue;
            }
            // 非法目录名（来自同步/导入的数据库内容）只跳过该行，不中断其余 skill 的同步
            if let Err(e) = ensure_safe_skill_dir(&skill.directory) {
                log::warn!("跳过同步非法 skill 记录 {}: {e}", skill.id);
                continue;
            }
            if let Err(e) = Self::sync_to_app_dir(skill, app) {
                // 外来条目无法备份时保持原样，不影响其余 skill 的同步
                if e.downcast_ref::<AppEntryBackupFailed>().is_some() {
                    log::warn!("跳过同步 Skill {} 到 {app:?}: {e}", skill.directory);
                    continue;
                }
                return Err(e);
            }
        }

        Ok(())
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

    /// 从仓库获取技能列表（下载后在阻塞线程池中扫描）
    async fn fetch_repo_skills(&self, repo: &SkillRepo) -> Result<Vec<DiscoverableSkill>> {
        let downloaded = timeout(std::time::Duration::from_secs(60), self.download_repo(repo))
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

        let mut resolved_repo = repo.clone();
        resolved_repo.branch = downloaded.branch.clone();
        // `downloaded` 移入闭包：扫描结束（或经 `?` 失败返回）时在阻塞线程中删除临时目录
        run_skill_blocking(move || {
            let mut skills = Vec::new();
            let scan_dir = downloaded.root();
            Self::scan_dir_recursive(scan_dir, scan_dir, &resolved_repo, &mut skills)?;
            Ok(skills)
        })
        .await
    }

    /// 递归扫描目录查找 SKILL.md
    fn scan_dir_recursive(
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
                Self::build_skill_from_metadata(&skill_md, &directory, &doc_path, repo)
            {
                skills.push(skill);
            }

            return Ok(());
        }

        for entry in fs::read_dir(current_dir)? {
            let entry = entry?;
            let path = entry.path();

            if path.is_dir() {
                Self::scan_dir_recursive(&path, base_dir, repo, skills)?;
            }
        }

        Ok(())
    }

    /// 从 SKILL.md 构建技能对象
    fn build_skill_from_metadata(
        skill_md: &Path,
        directory: &str,
        doc_path: &str,
        repo: &SkillRepo,
    ) -> Result<DiscoverableSkill> {
        let meta = Self::parse_skill_metadata_static(skill_md)?;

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

    /// 下载仓库并解压到临时目录。
    ///
    /// 返回的 [`DownloadedRepo`] 持有临时目录：调用方用完后丢弃即可删除，
    /// 超时丢弃整个 future、`?` 提前返回等任何路径都不会留下临时目录。
    /// 解压在阻塞线程池中进行，期间临时目录 guard 由解压闭包持有（见 [`run_in_temp_dir_blocking`]）。
    async fn download_repo(&self, repo: &SkillRepo) -> Result<DownloadedRepo> {
        let mut tmp = tempfile::tempdir()?;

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

            let result = match self.download_archive(&url).await {
                Ok(body) => {
                    // guard 随闭包移入阻塞线程并随结果交回；闭包 panic 时 guard 在其中被丢弃
                    let (returned, result) = Self::extract_repo_archive_blocking(body, tmp).await?;
                    tmp = returned;
                    result
                }
                Err(e) => Err(e),
            };
            match result {
                Ok(()) => {
                    return Ok(DownloadedRepo {
                        tmp,
                        branch: branch.to_string(),
                    });
                }
                Err(e) => {
                    // 超出解压预算时不再尝试其他分支，否则真实原因会被后续的 404 掩盖
                    // （返回时 `tmp` 被丢弃，临时目录随之删除）
                    if e.downcast_ref::<ArchiveTooLarge>().is_some() {
                        return Err(e);
                    }
                    // 失败分支可能留下的部分解压内容已在解压闭包中清空，下一个分支复用同一私有目录
                    last_error = Some(e);
                    continue;
                }
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("所有分支下载失败")))
    }

    /// 下载仓库 ZIP 到内存（受 `MAX_SKILL_ARCHIVE_BYTES` 限制）
    async fn download_archive(&self, url: &str) -> Result<Vec<u8>> {
        let client = crate::proxy::http_client::get();
        let mut response = client.get(url).send().await?;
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

        let budget = ExtractBudget::for_repo_archive();

        // 限制下载体积：先看 Content-Length，再在流式读取时累计校验（Content-Length 可能缺失或不实）
        if response
            .content_length()
            .is_some_and(|len| len > budget.max_bytes)
        {
            return Err(budget.too_large());
        }
        let mut body: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if (body.len() as u64).saturating_add(chunk.len() as u64) > budget.max_bytes {
                return Err(budget.too_large());
            }
            body.extend_from_slice(&chunk);
        }

        Ok(body)
    }

    /// 在阻塞线程池中把仓库 ZIP 解压到 `tmp`，并把临时目录 guard 连同解压结果交回。
    ///
    /// 解压失败时在阻塞线程中清空部分解压内容（保留目录本身，供下一个分支复用）。
    /// 只清空内容、保留 tempfile 以私有权限创建的目录：删除后再按同名重建
    /// 会在共享临时目录中留下可被他人抢先创建（例如换成符号链接）的窗口。
    async fn extract_repo_archive_blocking(
        body: Vec<u8>,
        tmp: tempfile::TempDir,
    ) -> Result<(tempfile::TempDir, Result<()>)> {
        run_in_temp_dir_blocking(tmp, move |dest| {
            let result = Self::extract_repo_archive(body, dest);
            if result.is_err() {
                clear_dir_contents(dest);
            }
            result
        })
        .await
    }

    /// 解压 GitHub 仓库归档（阻塞操作）
    fn extract_repo_archive(body: Vec<u8>, dest: &Path) -> Result<()> {
        let mut budget = ExtractBudget::for_repo_archive();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(body))?;
        if archive.is_empty() {
            return Err(anyhow::anyhow!(format_skill_error(
                "EMPTY_ARCHIVE",
                &[],
                Some("checkRepoUrl"),
            )));
        }

        // GitHub 归档的所有条目都位于 `<repo>-<branch>/` 根目录下，解压时剥离该根目录
        Self::extract_zip_with_symlinks(&mut archive, dest, true, &mut budget)
    }

    /// 解压 ZIP 并把其中的 symlink 条目物化为实际内容（两遍：先解压，再解析 symlink）
    fn extract_zip_with_symlinks<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
        dest: &Path,
        strip_root: bool,
        budget: &mut ExtractBudget,
    ) -> Result<()> {
        let symlinks = Self::extract_zip_archive(archive, dest, strip_root, budget)?;
        Self::resolve_symlinks_in_dir(dest, &symlinks, budget)
    }

    /// 安全解压 ZIP 到 `dest`，返回收集到的 symlink 条目 `(链接位置, 目标文本)`。
    ///
    /// - 条目名经 `enclosed_name()` 并进一步规范化，任何 `..`、绝对路径条目都会被跳过；
    /// - `strip_root` 为真时以第 0 个条目的首段作为根目录，丢弃根目录之外的条目并剥离根目录；
    /// - 条目数与解压后的字节数计入 `budget`，超出时返回 `ARCHIVE_TOO_LARGE`；
    /// - symlink 不会被创建为真实链接，只收集目标文本（上限 4 KiB）供后续物化。
    fn extract_zip_archive<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
        dest: &Path,
        strip_root: bool,
        budget: &mut ExtractBudget,
    ) -> Result<Vec<(PathBuf, String)>> {
        use std::io::Read;

        if archive.len() > budget.remaining_entries {
            return Err(budget.too_large());
        }

        let root: Option<PathBuf> = if strip_root && !archive.is_empty() {
            let first = archive.by_index(0)?;
            first
                .enclosed_name()
                .and_then(|path| normalize_archive_entry_path(&path))
                .and_then(|path| {
                    path.components()
                        .next()
                        .map(|c| PathBuf::from(c.as_os_str()))
                })
        } else {
            None
        };
        if strip_root && root.is_none() {
            log::warn!("无法确定归档根目录，跳过全部条目");
        }

        let mut symlinks: Vec<(PathBuf, String)> = Vec::new();

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            budget.charge_entries(1)?;

            let Some(entry_path) = file
                .enclosed_name()
                .and_then(|path| normalize_archive_entry_path(&path))
            else {
                log::warn!("跳过不安全的归档条目: {}", file.name());
                continue;
            };

            let relative_path = if strip_root {
                let Some(root) = root.as_deref() else {
                    continue;
                };
                match entry_path.strip_prefix(root) {
                    Ok(rest) => rest.to_path_buf(),
                    Err(_) => continue,
                }
            } else {
                entry_path
            };

            if relative_path.as_os_str().is_empty() {
                continue;
            }

            let outpath = dest.join(&relative_path);
            if !outpath.starts_with(dest) {
                log::warn!("跳过越界的归档条目: {}", file.name());
                continue;
            }

            if file.is_symlink() {
                // 读取 symlink 目标路径（限制长度，避免把巨大条目读进内存）
                let mut raw = Vec::new();
                (&mut file)
                    .take(MAX_SKILL_SYMLINK_TARGET_BYTES + 1)
                    .read_to_end(&mut raw)?;
                if raw.len() as u64 > MAX_SKILL_SYMLINK_TARGET_BYTES {
                    log::warn!("symlink 目标过长，跳过: {}", file.name());
                    continue;
                }
                let target = String::from_utf8_lossy(&raw).trim().to_string();
                symlinks.push((outpath, target));
            } else if file.is_dir() {
                fs::create_dir_all(&outpath)?;
            } else {
                if let Some(parent) = outpath.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut outfile = fs::File::create(&outpath)?;
                // 多读 1 字节以检测超限；实际写入量不超过剩余预算 + 1
                let limit = budget.remaining_bytes.saturating_add(1);
                let written = std::io::copy(&mut (&mut file).take(limit), &mut outfile)?;
                budget.charge_bytes(written)?;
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

        Self::write_skill_backup(skill, &source_path).map(Some)
    }

    /// 备份应用目录中的条目（而不是 SSOT），`meta.json` 的 `sourcePath` 记录该应用路径。
    fn backup_app_entry(skill: &InstalledSkill, path: &Path) -> Result<PathBuf> {
        Self::write_skill_backup(skill, path)
    }

    /// 在替换或删除不属于 CC Switch 的应用目录条目之前备份它。
    ///
    /// 失败时返回 [`AppEntryBackupFailed`]，调用方必须保持条目原样。
    fn backup_foreign_entry(skill: &InstalledSkill, path: &Path) -> Result<PathBuf> {
        match Self::backup_app_entry(skill, path) {
            Ok(backup_path) => {
                log::warn!(
                    "应用目录中的 {} 不是 CC Switch 管理的副本（用户自己的或被修改过），已备份到 {}",
                    path.display(),
                    backup_path.display()
                );
                Ok(backup_path)
            }
            Err(err) => Err(anyhow::Error::new(AppEntryBackupFailed {
                path: path.display().to_string(),
                reason: format!("{err:#}"),
            })),
        }
    }

    /// 把 `source_path`（skill 目录；应用目录中的同名普通文件也可以）复制到
    /// `skill-backups/<时间戳>_<名称>/skill`，并写入 `meta.json`。
    fn write_skill_backup(skill: &InstalledSkill, source_path: &Path) -> Result<PathBuf> {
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
            if source_path.is_dir() {
                Self::copy_dir_recursive(source_path, &skill_backup_dir)?;
            } else {
                let file_name = source_path
                    .file_name()
                    .ok_or_else(|| anyhow!("Invalid backup source: {}", source_path.display()))?;
                fs::create_dir_all(&skill_backup_dir)?;
                fs::copy(source_path, skill_backup_dir.join(file_name))
                    .with_context(|| format!("failed to copy {}", source_path.display()))?;
            }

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
            "Skill {} 已备份到 {}（来源: {}）",
            skill.name,
            backup_path.display(),
            source_path.display()
        );

        Ok(backup_path)
    }

    /// 解析 ZIP 中的符号链接：将目标内容复制到 symlink 位置
    ///
    /// GitHub ZIP 归档保留了 symlink 元数据，解压时可通过 `is_symlink()` 检测。
    /// 此方法将 symlink 解析为实际文件/目录内容（而非创建真实 symlink），
    /// 以确保跨平台兼容且 skill 内容自包含。
    ///
    /// 物化时复制的每个文件/目录都计入 `budget`；指向自身目录或祖先目录的 symlink
    /// （如 `a/loop -> ..`）会被跳过，否则复制会把目录复制进自身并无限递归。
    fn resolve_symlinks_in_dir(
        base_dir: &Path,
        symlinks: &[(PathBuf, String)],
        budget: &mut ExtractBudget,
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

            // symlink 本身从未落盘，无法 canonicalize；用规范化后的父目录 + 文件名得到其逻辑位置
            let logical_link = match (parent.canonicalize(), link_path.file_name()) {
                (Ok(canonical_parent), Some(file_name)) => canonical_parent.join(file_name),
                _ => {
                    log::warn!("无法解析 symlink 位置，跳过: {}", link_path.display());
                    continue;
                }
            };

            // 目标是链接所在目录或其祖先：复制会把目录复制进自身，跳过
            if logical_link.starts_with(&resolved) {
                log::warn!(
                    "Symlink 指向自身所在目录或其祖先，跳过: {} -> {}",
                    link_path.display(),
                    target
                );
                continue;
            }

            // 复制目标内容到 symlink 位置（计入解压预算）
            if resolved.is_dir() {
                Self::copy_dir_with_budget(&resolved, link_path, budget)?;
            } else if resolved.is_file() {
                budget.charge_entries(1)?;
                budget.charge_bytes(fs::metadata(&resolved)?.len())?;
                if let Some(parent) = link_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&resolved, link_path)?;
            }
        }
        Ok(())
    }

    /// 带预算的目录复制，仅用于在解压目录内物化 symlink。
    ///
    /// 每个复制的文件/目录都计入 `budget`；解压目录中不存在真实 symlink（解压时从不创建），
    /// 若遇到则跳过而不跟随。通用的 `copy_dir_recursive` 保持不变，供安装/迁移/备份使用。
    fn copy_dir_with_budget(src: &Path, dest: &Path, budget: &mut ExtractBudget) -> Result<()> {
        fs::create_dir_all(dest)?;

        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            let dest_path = dest.join(entry.file_name());

            budget.charge_entries(1)?;
            if file_type.is_dir() {
                Self::copy_dir_with_budget(&path, &dest_path, budget)?;
            } else if file_type.is_file() {
                budget.charge_bytes(entry.metadata()?.len())?;
                fs::copy(&path, &dest_path)?;
            } else {
                log::warn!("跳过非常规文件: {}", path.display());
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
        // 解压到临时目录（由 `extracted` 持有，函数返回时删除，包括所有 `?` 错误路径）
        let extracted = Self::extract_local_zip(zip_path)?;
        let temp_dir = extracted.path();

        // 扫描所有包含 SKILL.md 的目录
        let skill_dirs = Self::scan_skills_in_dir(temp_dir)?;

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

            // SSOT 中已有未登记的同名目录：与已登记的冲突一样跳过，不覆盖
            // （统一存储 `~/.agents/skills` 下它可能属于其他工具）
            let dest = ssot_dir.join(&install_name);
            if dest.exists() || Self::is_symlink(&dest) {
                log::warn!(
                    "Skill directory '{}' already exists in the SSOT but is not managed by CC Switch, skipping: {}",
                    install_name,
                    dest.display()
                );
                continue;
            }

            // 复制到 SSOT（先暂存再换入，复制失败不会留下半成品目录）
            Self::stage_and_swap_dir(&skill_dir, &dest)?;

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
            Self::sync_to_app_dir(&skill, current_app)?;

            log::info!(
                "Skill {} installed from ZIP, enabled for {:?}",
                skill.name,
                current_app
            );
            installed.push(skill);
        }

        Ok(installed)
    }

    /// 解压本地 ZIP 文件到临时目录。
    ///
    /// 返回的 guard 持有临时目录，调用方用完后丢弃即可删除（包括提前返回的错误路径）。
    fn extract_local_zip(zip_path: &Path) -> Result<tempfile::TempDir> {
        let file = fs::File::open(zip_path)
            .with_context(|| format!("Failed to open ZIP file: {}", zip_path.display()))?;

        let mut archive = zip::ZipArchive::new(file)
            .with_context(|| format!("Failed to read ZIP file: {}", zip_path.display()))?;

        if archive.is_empty() {
            return Err(anyhow!(format_skill_error(
                "EMPTY_ARCHIVE",
                &[],
                Some("checkZipContent"),
            )));
        }

        // 解压失败经 `?` 返回时 `temp_dir` 被丢弃，临时目录随之删除
        let temp_dir = tempfile::tempdir()?;
        let mut budget = ExtractBudget::for_local_zip();
        Self::extract_zip_with_symlinks(&mut archive, temp_dir.path(), false, &mut budget)?;

        Ok(temp_dir)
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
        repo.validate()?;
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
                if let Err(e) = skill_repo.validate() {
                    log::warn!(
                        "跳过 agents lock 文件中的非法仓库 {}/{}: {e}",
                        info.owner,
                        info.repo
                    );
                    continue;
                }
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

    #[test]
    // serial：与 backup/s3_sync/deeplink 等同样读写进程级 CC_SWITCH_TEST_HOME 的测试互斥，
    // EnvGuard 只负责恢复不提供互斥。
    #[serial_test::serial]
    fn get_app_skills_dir_honors_test_home_override() {
        // 回归：曾直呼 dirs::home_dir() 绕过 CC_SWITCH_TEST_HOME——Unix 上碰巧跟 $HOME
        // 一致所以测试能过，Windows 上 dirs 走 Known Folder API，测试隔离整体失效
        // （tests/skill_sync.rs 扫到 runner 真实用户目录）。
        struct EnvGuard(Option<std::ffi::OsString>);
        impl Drop for EnvGuard {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }
        let temp = tempdir().expect("tempdir");
        let _guard = EnvGuard(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());

        let dir =
            SkillService::get_app_skills_dir(&AppType::Claude).expect("resolve claude skills dir");
        assert!(
            dir.starts_with(temp.path()),
            "skills dir must live under the overridden test home, got {}",
            dir.display()
        );
    }

    #[test]
    fn ensure_safe_skill_dir_rejects_traversal_and_separators() {
        for bad in [
            "",
            "   ",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "/abs",
            "a\0b",
            "x/..",
            "../../victim",
            // Windows 会去掉末尾的 `.`/空格，这些名称会解析为 skills 根目录本身
            "...",
            ". ",
            ".. ",
        ] {
            let err = ensure_safe_skill_dir(bad).expect_err(&format!("{bad:?} must be rejected"));
            assert!(
                err.to_string().contains(&format!("{bad:?}")),
                "error should name the offending value: {err}"
            );
        }
    }

    #[test]
    fn ensure_safe_skill_dir_accepts_normal_and_dot_names() {
        for good in [
            "my-skill",
            ".hidden-skill",
            "技能",
            "skill.v2",
            "My Skill",
            "..double-dot",
        ] {
            ensure_safe_skill_dir(good).unwrap_or_else(|e| panic!("{good:?} rejected: {e}"));
        }
    }

    #[test]
    fn skill_repo_validate_rules() {
        let repo = |owner: &str, name: &str, branch: &str| SkillRepo {
            owner: owner.to_string(),
            name: name.to_string(),
            branch: branch.to_string(),
            enabled: true,
        };

        // 合法
        for (owner, name, branch) in [
            ("anthropics", "skills", "main"),
            ("owner", ".github", "main"),
            ("_org", "foo_bar.baz", "feature/x"),
            ("o", "n", "HEAD"),
            ("o", "n", ""),
            ("o", "n", "release-1.2"),
        ] {
            repo(owner, name, branch)
                .validate()
                .unwrap_or_else(|e| panic!("{owner}/{name}@{branch} rejected: {e}"));
        }

        // 非法 owner / name
        for (owner, name) in [
            ("a#b", "n"),
            ("o", ".."),
            ("o", "."),
            ("", "n"),
            ("o", ""),
            ("o", "a?b"),
            ("o", "a/b"),
            ("o w", "n"),
            ("o", "名字"),
        ] {
            assert!(
                repo(owner, name, "main").validate().is_err(),
                "{owner:?}/{name:?} should be rejected"
            );
        }
        assert!(repo(&"a".repeat(101), "n", "main").validate().is_err());
        assert!(repo(&"a".repeat(100), "n", "main").validate().is_ok());

        // 非法 branch
        for branch in [
            "x?y", "-x", "a..b", "a.lock", "a b", "a~1", "a^", "a:b", "a*", "a[b", "a\\b", "a#b",
            "a%20", "a@{1}", "a//b", "/a", "a/", "a.", "a\tb",
        ] {
            assert!(
                repo("o", "n", branch).validate().is_err(),
                "branch {branch:?} should be rejected"
            );
        }
        assert!(repo("o", "n", &"b".repeat(256)).validate().is_err());
        assert!(repo("o", "n", &"b".repeat(255)).validate().is_ok());
    }

    // ---------- SSOT 崩溃恢复 ----------

    /// 把 CC_SWITCH_TEST_HOME 指向临时目录，drop 时恢复
    struct TestHome {
        dir: tempfile::TempDir,
        original: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempdir().expect("tempdir");
            let original = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { dir, original }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            match self.original.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    /// 解析（并创建）SSOT，返回 (ssot, parent, name)
    fn ssot_under_test_home(home: &TestHome) -> (PathBuf, PathBuf, String) {
        let ssot = SkillService::get_ssot_dir().expect("resolve ssot");
        assert!(
            ssot.starts_with(home.dir.path()),
            "SSOT must live under the test home, got {}",
            ssot.display()
        );
        let parent = ssot.parent().expect("parent").to_path_buf();
        let name = ssot.file_name().unwrap().to_string_lossy().to_string();
        (ssot, parent, name)
    }

    #[test]
    #[serial_test::serial]
    fn get_ssot_dir_recovers_single_backup_when_empty() {
        let home = TestHome::new();
        let (ssot, parent, name) = ssot_under_test_home(&home);
        assert_eq!(fs::read_dir(&ssot).unwrap().count(), 0);

        // 空 SSOT + 恰好一个 `<name>.bak-<nonce>`
        let bak = parent.join(format!("{name}.bak-123"));
        write_skill(&bak.join("restored"), "Restored");
        assert_eq!(SkillService::get_ssot_dir().expect("recover"), ssot);
        assert!(ssot.join("restored").join("SKILL.md").is_file());
        assert!(!bak.exists());

        // SSOT 缺失 + 旧版本的 `<name>.bak`
        fs::remove_dir_all(&ssot).unwrap();
        let legacy = parent.join(format!("{name}.bak"));
        write_skill(&legacy.join("legacy"), "Legacy");
        SkillService::get_ssot_dir().expect("recover legacy");
        assert!(ssot.join("legacy").join("SKILL.md").is_file());
        assert!(!legacy.exists());

        // SSOT 非空时从不动备份
        let stale = parent.join(format!("{name}.bak-456"));
        write_skill(&stale.join("stale"), "Stale");
        SkillService::get_ssot_dir().expect("resolve");
        assert!(stale.join("stale").join("SKILL.md").is_file());
        assert!(!ssot.join("stale").exists());
        assert!(ssot.join("legacy").join("SKILL.md").is_file());
    }

    #[test]
    #[serial_test::serial]
    fn get_ssot_dir_ignores_ambiguous_backups() {
        let home = TestHome::new();
        let (ssot, parent, name) = ssot_under_test_home(&home);

        let bak1 = parent.join(format!("{name}.bak-123"));
        let bak2 = parent.join(format!("{name}.bak-456"));
        write_skill(&bak1.join("one"), "One");
        write_skill(&bak2.join("two"), "Two");

        assert_eq!(SkillService::get_ssot_dir().expect("resolve"), ssot);
        assert_eq!(
            fs::read_dir(&ssot).unwrap().count(),
            0,
            "ambiguous backups must not be restored"
        );
        assert!(bak1.join("one").join("SKILL.md").is_file());
        assert!(bak2.join("two").join("SKILL.md").is_file());

        // 当前进程创建的备份可能属于正在进行的换入：不参与恢复，也不计入候选
        fs::remove_dir_all(&bak2).unwrap();
        let own = parent.join(format!("{name}.bak-{}-999", std::process::id()));
        write_skill(&own.join("own"), "Own");
        SkillService::get_ssot_dir().expect("resolve");
        assert!(ssot.join("one").join("SKILL.md").is_file());
        assert!(own.join("own").join("SKILL.md").is_file());
        assert!(!bak1.exists());
    }

    // ---------- 归档解压加固 ----------

    enum ZipEntry<'a> {
        Dir(&'a str),
        File(&'a str, &'a [u8]),
        Symlink(&'a str, &'a str),
    }

    fn build_zip(entries: &[ZipEntry<'_>]) -> zip::ZipArchive<std::io::Cursor<Vec<u8>>> {
        zip::ZipArchive::new(std::io::Cursor::new(build_zip_bytes(entries))).expect("read zip")
    }

    fn build_zip_bytes(entries: &[ZipEntry<'_>]) -> Vec<u8> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        for entry in entries {
            match entry {
                ZipEntry::Dir(name) => writer.add_directory(*name, options).expect("add dir"),
                ZipEntry::File(name, body) => {
                    writer.start_file(*name, options).expect("start file");
                    writer.write_all(body).expect("write body");
                }
                ZipEntry::Symlink(name, target) => writer
                    .add_symlink(*name, *target, options)
                    .expect("add symlink"),
            }
        }
        writer.finish().expect("finish zip").into_inner()
    }

    fn assert_archive_too_large(result: Result<()>) {
        let err = result.expect_err("expected ARCHIVE_TOO_LARGE");
        assert!(
            err.downcast_ref::<ArchiveTooLarge>().is_some(),
            "unexpected error type: {err:#}"
        );
        assert!(
            err.to_string().contains("ARCHIVE_TOO_LARGE"),
            "unexpected error: {err}"
        );
    }

    fn dir_size(dir: &Path) -> u64 {
        let mut total = 0;
        for entry in fs::read_dir(dir).expect("read dir").flatten() {
            let file_type = entry.file_type().expect("file type");
            if file_type.is_dir() {
                total += dir_size(&entry.path());
            } else {
                total += entry.metadata().expect("metadata").len();
            }
        }
        total
    }

    #[test]
    fn extract_rejects_parent_dir_entries() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("outer").join("inner").join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let mut archive = build_zip(&[
            ZipEntry::Dir("root/"),
            ZipEntry::File("root/ok.txt", b"ok"),
            ZipEntry::File("root/../../escape.txt", b"pwned"),
            // enclosed_name() 接受它，但剥离根目录后会变成 `../sibling.txt`
            ZipEntry::File("root/../sibling.txt", b"pwned"),
            ZipEntry::File("root/sub/../../../escape.txt", b"pwned"),
        ]);
        assert!(
            archive.file_names().any(|n| n == "root/../sibling.txt"),
            "the writer must keep the raw traversal name for this test to be meaningful"
        );
        let mut budget = ExtractBudget::for_repo_archive();
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, true, &mut budget)
            .expect("unsafe entries are skipped, not fatal");

        assert_eq!(fs::read(dest.join("ok.txt")).expect("ok.txt"), b"ok");
        for dir in [
            dest.as_path(),
            dest.parent().unwrap(),
            dest.parent().unwrap().parent().unwrap(),
        ] {
            assert!(!dir.join("escape.txt").exists(), "{}", dir.display());
            assert!(!dir.join("sibling.txt").exists(), "{}", dir.display());
        }

        // 不剥离根目录时同样拒绝 `..`
        let mut archive = build_zip(&[
            ZipEntry::File("a/../../escape.txt", b"pwned"),
            ZipEntry::File("SKILL.md", b"skill"),
        ]);
        let mut budget = ExtractBudget::for_local_zip();
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, false, &mut budget)
            .expect("extract local zip");
        assert!(dest.join("SKILL.md").is_file());
        assert!(!dest.parent().unwrap().join("escape.txt").exists());
    }

    #[test]
    fn extract_rejects_absolute_entries() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("outer").join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let abs_name = format!("/cc-switch-zip-slip-{nonce}.txt");

        let mut archive = build_zip(&[
            ZipEntry::Dir("root/"),
            ZipEntry::File("root//abs/x", b"inside"),
        ]);
        let mut budget = ExtractBudget::for_repo_archive();
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, true, &mut budget)
            .expect("extract");
        // `root//abs/x` 的空段被忽略，只能落在 dest 内
        assert_eq!(fs::read(dest.join("abs").join("x")).expect("x"), b"inside");
        assert!(!temp.path().join("outer").join("abs").exists());

        let mut archive = build_zip(&[
            ZipEntry::File(&abs_name, b"pwned"),
            ZipEntry::File("ok.txt", b"ok"),
        ]);
        assert!(archive.file_names().any(|n| n == abs_name));
        let mut budget = ExtractBudget::for_local_zip();
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, false, &mut budget)
            .expect("extract");
        assert!(dest.join("ok.txt").is_file());
        assert!(
            !Path::new(&abs_name).exists(),
            "absolute entry escaped dest"
        );
        assert!(
            !dest.join(abs_name.trim_start_matches('/')).exists(),
            "absolute entries are skipped rather than re-rooted"
        );
    }

    #[test]
    fn extract_enforces_total_size_cap() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let big = vec![b'x'; 2048];
        let mut archive = build_zip(&[
            ZipEntry::Dir("root/"),
            ZipEntry::File("root/small.txt", b"small"),
            ZipEntry::File("root/big.bin", &big),
        ]);
        let mut budget = ExtractBudget::new(MAX_SKILL_ARCHIVE_ENTRIES, 1024, "checkRepoUrl");
        assert_archive_too_large(SkillService::extract_zip_with_symlinks(
            &mut archive,
            &dest,
            true,
            &mut budget,
        ));
        assert!(
            dir_size(&dest) <= 1024 + 1,
            "extraction must stop at the byte budget, wrote {}",
            dir_size(&dest)
        );

        // 默认预算的上限与文案
        let err = ExtractBudget::for_repo_archive().too_large().to_string();
        assert!(err.contains("512 MB"), "{err}");
        assert!(err.contains("10000"), "{err}");
    }

    #[test]
    fn extract_enforces_entry_count_cap() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let names: Vec<String> = (0..10).map(|i| format!("root/f{i}.txt")).collect();
        let mut entries = vec![ZipEntry::Dir("root/")];
        entries.extend(names.iter().map(|n| ZipEntry::File(n, b"x")));
        let mut archive = build_zip(&entries);

        let mut budget = ExtractBudget::new(5, MAX_SKILL_ARCHIVE_BYTES, "checkRepoUrl");
        assert_archive_too_large(SkillService::extract_zip_with_symlinks(
            &mut archive,
            &dest,
            true,
            &mut budget,
        ));
        assert_eq!(
            fs::read_dir(&dest).expect("read dest").count(),
            0,
            "an over-limit archive is rejected before anything is written"
        );

        // 恰好在上限内则正常解压
        let mut budget = ExtractBudget::new(11, MAX_SKILL_ARCHIVE_BYTES, "checkRepoUrl");
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, true, &mut budget)
            .expect("within entry cap");
        assert_eq!(fs::read_dir(&dest).expect("read dest").count(), 10);
    }

    #[test]
    fn symlink_to_ancestor_is_skipped() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let mut archive = build_zip(&[
            ZipEntry::Dir("root/"),
            ZipEntry::Dir("root/a/"),
            ZipEntry::File("root/a/f.txt", b"data"),
            ZipEntry::Symlink("root/a/loop", ".."),
            ZipEntry::Symlink("root/a/self", "."),
            ZipEntry::Symlink("root/a/up", "../a"),
        ]);
        assert!(archive.by_name("root/a/loop").expect("loop").is_symlink());
        let started = std::time::Instant::now();
        let mut budget = ExtractBudget::for_repo_archive();
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, true, &mut budget)
            .expect("self-referential links are skipped");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "extraction took {:?}",
            started.elapsed()
        );

        assert!(dest.join("a").join("f.txt").is_file());
        assert!(!dest.join("a").join("loop").exists());
        assert!(!dest.join("a").join("self").exists());
        assert!(!dest.join("a").join("up").exists());
    }

    #[test]
    fn symlink_amplification_hits_budget() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let budget_bytes: u64 = 100 * 1024;
        // 目标目录大于 budget/100，200 个链接的物化总量远超预算
        let payload = vec![b'y'; 2 * 1024];
        let names: Vec<String> = (0..200).map(|i| format!("root/link{i}")).collect();
        let mut entries = vec![
            ZipEntry::Dir("root/"),
            ZipEntry::Dir("root/big/"),
            ZipEntry::File("root/big/payload.bin", &payload),
        ];
        entries.extend(names.iter().map(|n| ZipEntry::Symlink(n, "big")));
        let mut archive = build_zip(&entries);

        let mut budget =
            ExtractBudget::new(MAX_SKILL_ARCHIVE_ENTRIES, budget_bytes, "checkRepoUrl");
        assert_archive_too_large(SkillService::extract_zip_with_symlinks(
            &mut archive,
            &dest,
            true,
            &mut budget,
        ));
        assert!(
            dir_size(&dest) <= budget_bytes,
            "symlink copies must stay within the budget, wrote {}",
            dir_size(&dest)
        );
    }

    #[test]
    fn symlink_to_sibling_file_and_dir_is_materialised() {
        let temp = tempdir().expect("tempdir");
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).expect("create dest");

        let mut archive = build_zip(&[
            ZipEntry::Dir("root/"),
            ZipEntry::Dir("root/skill/"),
            ZipEntry::File("root/skill/SKILL.md", b"---\nname: s\n---\n"),
            ZipEntry::Dir("root/shared/"),
            ZipEntry::File("root/shared/data.txt", b"shared data"),
            ZipEntry::Dir("root/shared/nested/"),
            ZipEntry::File("root/shared/nested/deep.txt", b"deep"),
            ZipEntry::Symlink("root/skill/data.txt", "../shared/data.txt"),
            ZipEntry::Symlink("root/skill/shared", "../shared"),
            ZipEntry::Symlink("root/skill/missing", "../does-not-exist"),
            ZipEntry::Symlink("root/skill/outside", "../../outside"),
        ]);
        let mut budget = ExtractBudget::for_repo_archive();
        SkillService::extract_zip_with_symlinks(&mut archive, &dest, true, &mut budget)
            .expect("extract");

        let skill = dest.join("skill");
        assert_eq!(
            fs::read(skill.join("data.txt")).expect("file link"),
            b"shared data"
        );
        assert_eq!(
            fs::read(skill.join("shared").join("nested").join("deep.txt")).expect("dir link"),
            b"deep"
        );
        for path in [skill.join("data.txt"), skill.join("shared")] {
            assert!(
                !fs::symlink_metadata(&path)
                    .expect("metadata")
                    .file_type()
                    .is_symlink(),
                "{} must be materialised, not linked",
                path.display()
            );
        }
        assert!(!skill.join("missing").exists());
        assert!(!skill.join("outside").exists());
        assert_eq!(
            fs::read(dest.join("shared").join("data.txt")).expect("original"),
            b"shared data"
        );
    }

    #[test]
    fn clear_dir_contents_keeps_the_directory_itself() {
        let temp = tempdir().expect("tempdir");
        let dir = temp.path().join("download");
        let outside = temp.path().join("outside");
        write_skill(&dir.join("partial").join("nested"), "Partial");
        fs::write(dir.join("loose.txt"), "x").expect("write file");
        write_skill(&outside, "Outside");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.join("link")).expect("symlink");

        clear_dir_contents(&dir);

        assert!(dir.is_dir(), "the directory itself must be kept");
        assert_eq!(fs::read_dir(&dir).expect("read dir").count(), 0);
        assert!(
            outside.join("SKILL.md").is_file(),
            "link targets must not be followed"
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

    // ---------- 暂存换入与临时目录 guard ----------

    /// 列出 `dir` 中由暂存换入产生的 `.tmp-*`/`.old-*` 兄弟目录
    fn swap_siblings(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|name| name.contains(".tmp-") || name.contains(".old-"))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 读取目录树中所有条目（相对路径 -> 文件内容；目录为 `None`），用于逐字节比较
    fn snapshot_tree(dir: &Path) -> std::collections::BTreeMap<String, Option<Vec<u8>>> {
        fn walk(
            base: &Path,
            current: &Path,
            out: &mut std::collections::BTreeMap<String, Option<Vec<u8>>>,
        ) {
            for entry in fs::read_dir(current).expect("read dir").flatten() {
                let path = entry.path();
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                let file_type = entry.file_type().expect("file type");
                if file_type.is_dir() {
                    out.insert(rel, None);
                    walk(base, &path, out);
                } else if file_type.is_symlink() {
                    let target = fs::read_link(&path).expect("read link");
                    out.insert(
                        format!("{rel} -> link"),
                        Some(target.to_string_lossy().as_bytes().to_vec()),
                    );
                } else {
                    out.insert(rel, Some(fs::read(&path).expect("read file")));
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    /// 构造一个包含悬空 symlink 的源目录：`copy_dir_recursive` 复制到该条目时 `fs::copy` 失败
    #[cfg(unix)]
    fn source_with_dangling_link(dir: &Path) {
        write_skill(dir, "Broken");
        fs::write(dir.join("a.txt"), "new content").expect("write file");
        std::os::unix::fs::symlink(dir.join("missing-target"), dir.join("zz-dangling"))
            .expect("create dangling symlink");
    }

    #[test]
    #[cfg(unix)]
    fn stage_and_swap_keeps_old_dest_on_copy_error() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        source_with_dangling_link(&source);
        let parent = temp.path().join("ssot");
        let dest = parent.join("my-skill");
        write_skill(&dest, "Existing");
        fs::write(dest.join("prompt.md"), "keep me").expect("write prompt");
        let before = snapshot_tree(&dest);

        SkillService::stage_and_swap_dir(&source, &dest)
            .expect_err("copying a dangling symlink must fail");

        assert_eq!(snapshot_tree(&dest), before, "dest must be byte-identical");
        assert!(
            swap_siblings(&parent).is_empty(),
            "no staging leftovers: {:?}",
            swap_siblings(&parent)
        );
    }

    /// 命令层用 `e.to_string()` 把错误交给前端（只含最外层信息），
    /// 因此复制失败的错误信息本身必须带上底层的系统原因
    #[test]
    #[cfg(unix)]
    fn stage_and_swap_copy_error_message_keeps_os_reason() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        source_with_dangling_link(&source);
        let dest = temp.path().join("ssot").join("my-skill");

        let err = SkillService::stage_and_swap_dir(&source, &dest)
            .expect_err("copying a dangling symlink must fail");

        let ipc = err.to_string();
        assert!(
            ipc.contains("os error"),
            "the IPC error string lost the OS reason: {ipc}"
        );
        assert!(
            ipc.contains(&dest.display().to_string()),
            "the message names the destination: {ipc}"
        );
        assert!(
            !ipc.contains(".tmp-"),
            "the already-removed staging dir is not the useful path: {ipc}"
        );
    }

    #[test]
    #[cfg(unix)]
    fn stage_and_swap_leaves_no_partial_dest_on_copy_error() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        source_with_dangling_link(&source);
        let parent = temp.path().join("ssot");
        let dest = parent.join("my-skill");

        SkillService::stage_and_swap_dir(&source, &dest)
            .expect_err("copying a dangling symlink must fail");

        assert!(
            !dest.exists() && !SkillService::is_symlink(&dest),
            "no partial dest may be left behind"
        );
        assert!(
            swap_siblings(&parent).is_empty(),
            "no staging leftovers: {:?}",
            swap_siblings(&parent)
        );
    }

    #[test]
    fn stage_and_swap_replaces_content_and_cleans_siblings() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        write_skill(&source, "New");
        fs::create_dir_all(source.join("nested")).expect("create nested");
        fs::write(source.join("nested").join("data.txt"), "new data").expect("write data");

        let parent = temp.path().join("ssot");
        let dest = parent.join("my-skill");
        write_skill(&dest, "Old");
        fs::write(dest.join("stale.txt"), "stale").expect("write stale");

        SkillService::stage_and_swap_dir(&source, &dest).expect("swap succeeds");

        assert_eq!(snapshot_tree(&dest), snapshot_tree(&source));
        assert!(!dest.join("stale.txt").exists(), "old content is replaced");
        assert!(swap_siblings(&parent).is_empty());

        // 目标不存在时直接换入；源目录不要求 SKILL.md
        let plain = temp.path().join("plain");
        fs::create_dir_all(&plain).expect("create plain");
        fs::write(plain.join("readme.txt"), "no manifest").expect("write readme");
        let fresh = parent.join("fresh");
        SkillService::stage_and_swap_dir(&plain, &fresh).expect("swap into missing dest");
        assert_eq!(
            fs::read_to_string(fresh.join("readme.txt")).expect("read"),
            "no manifest"
        );
        assert!(swap_siblings(&parent).is_empty());
    }

    #[test]
    #[cfg(unix)]
    fn stage_and_swap_replaces_symlink_dest_without_touching_target() {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("source");
        write_skill(&source, "New");
        let target = temp.path().join("link-target");
        write_skill(&target, "Target");
        let parent = temp.path().join("app");
        fs::create_dir_all(&parent).expect("create app dir");
        let dest = parent.join("my-skill");
        std::os::unix::fs::symlink(&target, &dest).expect("symlink");

        SkillService::stage_and_swap_dir(&source, &dest).expect("swap succeeds");

        assert!(!SkillService::is_symlink(&dest), "dest is now a real dir");
        assert_eq!(snapshot_tree(&dest), snapshot_tree(&source));
        assert!(
            target.join("SKILL.md").is_file(),
            "the old link target must not be deleted"
        );
        assert!(swap_siblings(&parent).is_empty());
    }

    #[test]
    fn downloaded_repo_tempdir_removed_on_drop() {
        let downloaded = DownloadedRepo {
            tmp: tempfile::tempdir().expect("tempdir"),
            branch: "main".to_string(),
        };
        let root = downloaded.root().to_path_buf();
        write_skill(&root.join("skills").join("demo"), "Demo");
        assert!(root.is_dir());

        drop(downloaded);

        assert!(!root.exists(), "the temp dir must be removed on drop");
    }

    #[test]
    fn extract_local_zip_guard_removes_dir_on_drop() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let temp = tempdir().expect("tempdir");
        let zip_path = temp.path().join("skill.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip_path).expect("create zip"));
        let options = SimpleFileOptions::default();
        writer
            .start_file("demo/SKILL.md", options)
            .expect("start file");
        writer
            .write_all(b"---\nname: Demo\n---\n")
            .expect("write body");
        writer.finish().expect("finish zip");

        let extracted = SkillService::extract_local_zip(&zip_path).expect("extract");
        let root = extracted.path().to_path_buf();
        assert!(root.join("demo").join("SKILL.md").is_file());

        drop(extracted);

        assert!(!root.exists(), "the extraction dir must be removed on drop");
    }

    // ---------- 阻塞线程池 ----------

    #[tokio::test]
    async fn run_skill_blocking_uses_another_thread() {
        let caller = std::thread::current().id();
        let inner = run_skill_blocking(|| Ok(std::thread::current().id()))
            .await
            .expect("blocking task should succeed");
        assert_ne!(caller, inner, "closure must not run on the caller thread");
    }

    #[tokio::test]
    async fn run_skill_blocking_passes_errors_through_and_maps_panics() {
        // 闭包的错误原样透传：调用方仍可 downcast 出具体错误类型
        let err = run_skill_blocking(|| {
            Err::<(), _>(anyhow::Error::new(AppEntryBackupFailed {
                path: "/x".to_string(),
                reason: "boom".to_string(),
            }))
        })
        .await
        .expect_err("closure error should propagate");
        assert!(
            err.downcast_ref::<AppEntryBackupFailed>().is_some(),
            "unexpected error: {err:#}"
        );

        let err = run_skill_blocking(|| -> Result<()> { panic!("extraction exploded") })
            .await
            .expect_err("a panic should be mapped to an error");
        assert!(
            err.to_string().contains("Skill background task failed"),
            "unexpected error: {err}"
        );
    }

    /// GitHub 风格的仓库归档：所有条目位于 `<repo>-<branch>/` 根目录下
    fn github_style_repo_zip() -> Vec<u8> {
        build_zip_bytes(&[
            ZipEntry::Dir("repo-main/"),
            ZipEntry::File("repo-main/README.md", b"readme"),
            ZipEntry::Dir("repo-main/skills/"),
            ZipEntry::Dir("repo-main/skills/demo/"),
            ZipEntry::File(
                "repo-main/skills/demo/SKILL.md",
                b"---\nname: Demo\ndescription: Demo skill\n---\n",
            ),
            ZipEntry::File("repo-main/skills/demo/prompt.md", b"hello"),
            ZipEntry::Symlink("repo-main/skills/demo/alias.md", "prompt.md"),
        ])
    }

    #[tokio::test]
    async fn extract_repo_archive_on_blocking_pool_produces_tree() {
        let tmp = tempdir().expect("tempdir");
        let root = tmp.path().to_path_buf();

        let (tmp, result) =
            SkillService::extract_repo_archive_blocking(github_style_repo_zip(), tmp)
                .await
                .expect("blocking task should not fail");
        result.expect("extraction should succeed");
        assert_eq!(tmp.path(), root, "the same temp dir guard is handed back");

        assert!(
            !root.join("repo-main").exists(),
            "the archive root must be stripped"
        );
        assert_eq!(fs::read(root.join("README.md")).expect("readme"), b"readme");
        let demo = root.join("skills").join("demo");
        assert!(demo.join("SKILL.md").is_file());
        assert_eq!(fs::read(demo.join("prompt.md")).expect("prompt"), b"hello");
        // symlink 条目被物化为普通文件
        let alias = demo.join("alias.md");
        assert!(!alias.symlink_metadata().expect("alias").is_symlink());
        assert_eq!(fs::read(&alias).expect("alias"), b"hello");

        // 解压结果可被扫描出 skill
        let repo = SkillRepo {
            owner: "owner".to_string(),
            name: "repo".to_string(),
            branch: "main".to_string(),
            enabled: true,
        };
        let mut skills = Vec::new();
        SkillService::scan_dir_recursive(&root, &root, &repo, &mut skills).expect("scan");
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].directory, "skills/demo");
        assert_eq!(skills[0].name, "Demo");

        drop(tmp);
        assert!(!root.exists(), "the temp dir must be removed on drop");
    }

    #[tokio::test]
    async fn extract_repo_archive_failure_clears_partial_output_but_keeps_dir() {
        // `a` 先作为文件写出，随后 `a/b` 需要把它当作目录：第二个条目必然失败
        let body = build_zip_bytes(&[
            ZipEntry::Dir("repo-main/"),
            ZipEntry::File("repo-main/a", b"file"),
            ZipEntry::File("repo-main/a/b", b"nested"),
        ]);
        let tmp = tempdir().expect("tempdir");
        let root = tmp.path().to_path_buf();

        let (tmp, result) = SkillService::extract_repo_archive_blocking(body, tmp)
            .await
            .expect("blocking task should not fail");
        assert!(result.is_err(), "a conflicting entry must fail extraction");
        assert!(root.is_dir(), "the private temp dir itself is kept");
        assert_eq!(
            fs::read_dir(&root).expect("read dir").count(),
            0,
            "partial output must be cleared for the next branch"
        );
        drop(tmp);
    }

    #[tokio::test]
    async fn dropped_extraction_future_still_cleans_temp_dir() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let tmp = tempdir().expect("tempdir");
        let root = tmp.path().to_path_buf();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();

        let work = run_in_temp_dir_blocking(tmp, move |dest| {
            fs::write(dest.join("partial.txt"), b"partial")?;
            started_tx.send(()).expect("signal start");
            release_rx.recv().expect("wait for release");
            // 模拟外层放弃后解压器继续写入（`extract_zip_archive` 中的 create_dir_all）
            let late = dest.join("late").join("nested");
            fs::create_dir_all(&late)?;
            fs::write(late.join("file.txt"), b"late")?;
            Ok(())
        });

        // 与 `download_repo` 外层的超时相同：闭包仍阻塞时外层 future 被丢弃
        let outcome = tokio::time::timeout(Duration::from_millis(100), work).await;
        assert!(
            outcome.is_err(),
            "the outer future must time out while the closure is blocked"
        );

        started_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the closure must be running");
        assert!(
            root.join("partial.txt").is_file(),
            "the closure still owns the temp dir after the outer future is dropped"
        );

        release_tx.send(()).expect("release the closure");

        let deadline = Instant::now() + Duration::from_secs(10);
        while root.exists() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            !root.exists(),
            "the temp dir must be removed once the abandoned closure finishes"
        );
    }

    /// 用普通文件占住 `skill-backups`：创建备份目录必然失败（不依赖 chmod，root 下同样有效）。
    ///
    /// 先确认该路径位于测试 HOME 下，避免在真实配置目录中留下占位文件。
    fn block_backup_dir(home: &TestHome) -> PathBuf {
        let backup_dir = get_app_config_dir().join("skill-backups");
        assert!(
            backup_dir.starts_with(home.dir.path()),
            "skill-backups must live under the test home, got {}",
            backup_dir.display()
        );
        fs::create_dir_all(backup_dir.parent().expect("config dir")).expect("create config dir");
        fs::write(&backup_dir, "not a directory").expect("block backup dir");
        backup_dir
    }

    /// 在（测试 HOME 下的）Claude skills 目录中写入一个用户自己的同名目录（无复制标记）
    fn foreign_claude_entry(home: &TestHome, directory: &str) -> PathBuf {
        let app_entry = SkillService::get_app_skills_dir(&AppType::Claude)
            .expect("claude skills dir")
            .join(directory);
        assert!(
            app_entry.starts_with(home.dir.path()),
            "the Claude skills dir must live under the test home, got {}",
            app_entry.display()
        );
        write_skill(&app_entry, "Edited by user");
        fs::write(app_entry.join("notes.md"), "keep me").expect("write notes");
        app_entry
    }

    #[test]
    #[serial_test::serial]
    fn replace_installed_skill_dir_aborts_when_backup_fails() {
        let home = TestHome::new();
        let (ssot, _, _) = ssot_under_test_home(&home);
        let dest = ssot.join("update-me");
        write_skill(&dest, "Installed");
        fs::write(dest.join("prompt.md"), "installed").expect("write prompt");
        let before = snapshot_tree(&dest);

        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("update-me");
        write_skill(&source, "Remote");
        fs::write(source.join("prompt.md"), "remote").expect("write prompt");

        let backup_dir = block_backup_dir(&home);

        let skill = InstalledSkill {
            id: "owner/repo:update-me".to_string(),
            name: "Installed".to_string(),
            description: None,
            directory: "update-me".to_string(),
            repo_owner: Some("owner".to_string()),
            repo_name: Some("repo".to_string()),
            repo_branch: Some("main".to_string()),
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        };

        let err = SkillService::replace_installed_skill_dir(&skill, &source, &dest)
            .expect_err("a failed backup must abort the update");
        // 命令层用 `e.to_string()` 把错误交给前端：信息中必须带上备份失败的原因
        let ipc = err.to_string();
        assert!(
            ipc.contains("update-me") && ipc.contains("os error"),
            "the IPC error string lost the cause: {ipc}"
        );
        assert_eq!(snapshot_tree(&dest), before, "SSOT dir must be untouched");
        assert!(swap_siblings(&ssot).is_empty());

        // 备份恢复可用后，同一调用备份旧内容并换入新内容
        fs::remove_file(&backup_dir).expect("unblock backup dir");
        SkillService::replace_installed_skill_dir(&skill, &source, &dest).expect("update");
        assert_eq!(
            fs::read_to_string(dest.join("prompt.md")).expect("read"),
            "remote"
        );
        let backups: Vec<_> = fs::read_dir(&backup_dir)
            .expect("backup dir")
            .flatten()
            .collect();
        assert_eq!(backups.len(), 1, "exactly one backup is created");
        assert_eq!(
            fs::read_to_string(backups[0].path().join("skill").join("prompt.md")).expect("read"),
            "installed"
        );
    }

    // ---------- 应用目录条目归属 ----------

    #[test]
    fn classify_app_entry_cases() {
        let temp = tempdir().expect("tempdir");
        let ssot = temp.path().join("ssot");
        let ssot_skill = ssot.join("demo");
        write_skill(&ssot_skill, "Demo");
        fs::write(ssot_skill.join("prompt.md"), "v1").expect("write prompt");
        let app = temp.path().join("app");
        fs::create_dir_all(&app).expect("create app dir");
        let classify =
            |name: &str| SkillService::classify_app_entry(&app.join(name), &ssot, &ssot_skill);

        assert_eq!(classify("missing"), AppEntry::Missing);

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&ssot_skill, app.join("ssot-link")).expect("ssot link");
            assert_eq!(classify("ssot-link"), AppEntry::SsotLink);

            let elsewhere = temp.path().join("elsewhere");
            write_skill(&elsewhere, "Elsewhere");
            symlink(&elsewhere, app.join("other-link")).expect("other link");
            assert_eq!(classify("other-link"), AppEntry::OtherLink);
            symlink(temp.path().join("nope"), app.join("dangling")).expect("dangling link");
            assert_eq!(classify("dangling"), AppEntry::OtherLink);
        }

        // 无标记的旧版副本：与 SSOT 一致才属于我们
        SkillService::copy_dir_recursive(&ssot_skill, &app.join("legacy")).expect("copy");
        assert_eq!(classify("legacy"), AppEntry::OwnedCopy);

        // 有标记的副本：哈希与标记一致即属于我们（与 SSOT 无关）
        let marked = app.join("marked");
        SkillService::copy_dir_recursive(&ssot_skill, &marked).expect("copy");
        let marked_hash = SkillService::compute_dir_hash(&marked).expect("hash");
        fs::write(marked.join(COPY_MARKER_FILE), format!("{marked_hash}\n")).expect("marker");
        assert_eq!(classify("marked"), AppEntry::OwnedCopy);

        // 编辑过的有标记副本
        let edited = app.join("edited");
        SkillService::copy_dir_recursive(&marked, &edited).expect("copy");
        fs::write(edited.join("prompt.md"), "user edit").expect("edit");
        assert_eq!(classify("edited"), AppEntry::Foreign);

        // 用户手写的目录（无标记、内容不同于 SSOT）与普通文件
        let hand_written = app.join("hand-written");
        write_skill(&hand_written, "Mine");
        assert_eq!(classify("hand-written"), AppEntry::Foreign);
        fs::write(app.join("plain-file"), "file").expect("write file");
        assert_eq!(classify("plain-file"), AppEntry::Foreign);

        // SSOT 变更后：有标记的未修改副本仍属于我们，无标记的旧版副本不再能证明归属
        let v1_hash = SkillService::compute_dir_hash(&ssot_skill).expect("hash v1");
        fs::write(ssot_skill.join("prompt.md"), "v2").expect("update ssot");
        assert_eq!(classify("marked"), AppEntry::OwnedCopy);
        assert_eq!(classify("legacy"), AppEntry::Foreign);

        // ……除非给出变更前的 SSOT 哈希（更新时）：与旧内容一致的无标记副本仍属于我们，
        // 内容不同的无标记目录与编辑过的有标记副本仍是 Foreign
        let classify_after_update = |name: &str| {
            SkillService::classify_app_entry_with(
                &app.join(name),
                &ssot,
                &ssot_skill,
                Some(v1_hash.as_str()),
            )
        };
        assert_eq!(classify_after_update("legacy"), AppEntry::OwnedCopy);
        assert_eq!(classify_after_update("marked"), AppEntry::OwnedCopy);
        assert_eq!(classify_after_update("edited"), AppEntry::Foreign);
        assert_eq!(classify_after_update("hand-written"), AppEntry::Foreign);
        assert_eq!(classify_after_update("plain-file"), AppEntry::Foreign);

        // 无法计算哈希（悬空链接）视为 Foreign
        #[cfg(unix)]
        {
            let broken = app.join("broken");
            SkillService::copy_dir_recursive(&ssot_skill, &broken).expect("copy");
            std::os::unix::fs::symlink(temp.path().join("gone"), broken.join("data.txt"))
                .expect("dangling inner link");
            assert_eq!(classify("broken"), AppEntry::Foreign);
        }
    }

    #[test]
    fn copy_marker_is_rewritten() {
        let temp = tempdir().expect("tempdir");
        // 源目录自带旧标记（例如从带标记的应用副本导入的 SSOT 目录）
        let source = temp.path().join("ssot").join("demo");
        write_skill(&source, "Demo");
        fs::write(source.join("prompt.md"), "v1").expect("write prompt");
        fs::write(source.join(COPY_MARKER_FILE), "stale-hash").expect("stale marker");
        let dest = temp.path().join("app").join("demo");

        SkillService::replace_dest_with_copy(&source, &dest, "demo").expect("copy");

        let source_hash = SkillService::compute_dir_hash(&source).expect("hash source");
        let marker = fs::read_to_string(dest.join(COPY_MARKER_FILE)).expect("read marker");
        assert_eq!(marker, source_hash, "marker holds the copy's hash");
        assert_eq!(
            SkillService::compute_dir_hash(&dest).expect("hash dest"),
            source_hash,
            "the marker itself is ignored by the hash"
        );
        assert_eq!(
            fs::read_to_string(source.join(COPY_MARKER_FILE)).expect("source marker"),
            "stale-hash",
            "the source is never modified"
        );
        assert_eq!(
            SkillService::classify_app_entry(&dest, temp.path(), &source),
            AppEntry::OwnedCopy
        );

        // SSOT 更新后再次复制：标记随内容更新
        fs::write(source.join("prompt.md"), "v2").expect("update source");
        SkillService::replace_dest_with_copy(&source, &dest, "demo").expect("recopy");
        let new_hash = SkillService::compute_dir_hash(&source).expect("hash source");
        assert_ne!(new_hash, source_hash);
        assert_eq!(
            fs::read_to_string(dest.join(COPY_MARKER_FILE)).expect("read marker"),
            new_hash
        );
        assert_eq!(
            fs::read_to_string(dest.join("prompt.md")).expect("read"),
            "v2"
        );
    }

    #[test]
    #[serial_test::serial]
    fn toggle_disable_keeps_entry_when_backup_fails() {
        let home = TestHome::new();
        let (ssot, _, _) = ssot_under_test_home(&home);
        write_skill(&ssot.join("foo"), "Managed");

        let db = Arc::new(Database::memory().expect("memory db"));
        db.save_skill(&InstalledSkill {
            id: "local:foo".to_string(),
            name: "Managed".to_string(),
            description: None,
            directory: "foo".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::only(&AppType::Claude),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save skill");

        // Claude 中的同名目录被用户改过（不同于 SSOT、无标记）
        let app_entry = foreign_claude_entry(&home, "foo");
        let before = snapshot_tree(&app_entry);

        block_backup_dir(&home);

        for enabled in [false, true] {
            let err = SkillService::toggle_app(&db, "local:foo", &AppType::Claude, enabled)
                .expect_err("a failed backup must abort the toggle");
            assert!(
                err.downcast_ref::<AppEntryBackupFailed>().is_some(),
                "unexpected error: {err:#}"
            );
            assert!(err.to_string().contains("APP_ENTRY_BACKUP_FAILED"), "{err}");
            assert_eq!(
                snapshot_tree(&app_entry),
                before,
                "the entry must be untouched"
            );
            let row = db
                .get_installed_skill("local:foo")
                .expect("query")
                .expect("row");
            assert!(row.apps.claude, "DB apps must be unchanged");
            assert!(!row.apps.codex);
        }
    }

    #[test]
    fn plain_error_message_renders_app_entry_backup_failure_as_text() {
        let err = anyhow::Error::new(AppEntryBackupFailed {
            path: "/home/u/.claude/skills/foo".to_string(),
            reason: "File exists (os error 17)".to_string(),
        });
        // 交给 skills 命令的结构化错误保持不变（前端据此本地化）
        let structured: serde_json::Value =
            serde_json::from_str(&err.to_string()).expect("Display stays structured JSON");
        assert_eq!(structured["code"], "APP_ENTRY_BACKUP_FAILED");

        let plain = SkillService::plain_error_message(&err);
        assert!(!plain.contains("{\"code\""), "{plain}");
        assert!(plain.contains("/home/u/.claude/skills/foo"), "{plain}");
        assert!(plain.contains("File exists (os error 17)"), "{plain}");

        let other = anyhow!("Skill not found: local:foo");
        assert_eq!(
            SkillService::plain_error_message(&other),
            "Skill not found: local:foo"
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn install_existing_skill_keeps_db_when_backup_fails() {
        let home = TestHome::new();
        let (ssot, _, _) = ssot_under_test_home(&home);
        write_skill(&ssot.join("foo"), "Managed");

        // 同一仓库已安装、仅对 Codex 启用：再次安装只会为 Claude 启用（不下载）
        let db = Arc::new(Database::memory().expect("memory db"));
        db.save_skill(&InstalledSkill {
            id: "owner/repo:foo".to_string(),
            name: "Managed".to_string(),
            description: None,
            directory: "foo".to_string(),
            repo_owner: Some("owner".to_string()),
            repo_name: Some("repo".to_string()),
            repo_branch: Some("main".to_string()),
            readme_url: None,
            apps: SkillApps::only(&AppType::Codex),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save skill");

        let app_entry = foreign_claude_entry(&home, "foo");
        let before = snapshot_tree(&app_entry);
        block_backup_dir(&home);

        let discoverable = DiscoverableSkill {
            key: "owner/repo:foo".to_string(),
            name: "Managed".to_string(),
            description: String::new(),
            directory: "foo".to_string(),
            readme_url: None,
            repo_owner: "owner".to_string(),
            repo_name: "repo".to_string(),
            repo_branch: "main".to_string(),
        };
        let err = SkillService::new()
            .install(&db, &discoverable, &AppType::Claude)
            .await
            .expect_err("a failed backup must abort the install");
        assert!(
            err.downcast_ref::<AppEntryBackupFailed>().is_some(),
            "unexpected error: {err:#}"
        );
        assert_eq!(
            snapshot_tree(&app_entry),
            before,
            "the entry must be untouched"
        );
        let row = db
            .get_installed_skill("owner/repo:foo")
            .expect("query")
            .expect("row");
        assert!(!row.apps.claude, "Claude must not be marked enabled");
        assert!(row.apps.codex);
    }

    // ---------- 更新时的旧版（无标记）应用副本 ----------

    /// 已安装的 v1 skill `foo`（对 Claude 与 Codex 启用），应用目录中各有一份无标记的旧版副本。
    ///
    /// 返回 (db, skill, ssot skill dir, 应用条目)。调用方负责设置同步方式。
    fn installed_skill_with_legacy_copies(
        home: &TestHome,
    ) -> (Arc<Database>, InstalledSkill, PathBuf, Vec<PathBuf>) {
        let (ssot, _, _) = ssot_under_test_home(home);
        let installed = ssot.join("foo");
        write_skill(&installed, "Foo");
        fs::write(installed.join("prompt.md"), "v1").expect("write v1");
        let v1_hash = SkillService::compute_dir_hash(&installed).expect("hash v1");

        let mut apps = SkillApps::only(&AppType::Claude);
        apps.set_enabled_for(&AppType::Codex, true);
        let skill = InstalledSkill {
            id: "owner/repo:foo".to_string(),
            name: "Foo".to_string(),
            description: None,
            directory: "foo".to_string(),
            repo_owner: Some("owner".to_string()),
            repo_name: Some("repo".to_string()),
            repo_branch: Some("main".to_string()),
            readme_url: None,
            apps,
            installed_at: 0,
            content_hash: Some(v1_hash.clone()),
            updated_at: 0,
        };
        let db = Arc::new(Database::memory().expect("memory db"));
        db.save_skill(&skill).expect("save skill");

        // v3.19 之前复制的副本：与 SSOT v1 一致、没有复制标记
        let entries: Vec<PathBuf> = [AppType::Claude, AppType::Codex]
            .iter()
            .map(|app| {
                let entry = SkillService::get_app_skills_dir(app)
                    .expect("app dir")
                    .join("foo");
                assert!(entry.starts_with(home.dir.path()));
                SkillService::copy_dir_recursive(&installed, &entry).expect("legacy copy");
                assert_eq!(SkillService::compute_dir_hash(&entry).unwrap(), v1_hash);
                assert_eq!(
                    SkillService::classify_app_entry(&entry, &ssot, &installed),
                    AppEntry::OwnedCopy
                );
                entry
            })
            .collect();

        (db, skill, installed, entries)
    }

    /// 仓库中 `skills/foo` 的 v2 内容
    fn downloaded_foo_v2() -> DownloadedRepo {
        let downloaded = DownloadedRepo {
            tmp: tempfile::tempdir().expect("tempdir"),
            branch: "main".to_string(),
        };
        let remote = downloaded.root().join("skills").join("foo");
        write_skill(&remote, "Foo");
        fs::write(remote.join("prompt.md"), "v2").expect("write v2");
        downloaded
    }

    fn owner_repo() -> SkillRepo {
        SkillRepo {
            owner: "owner".to_string(),
            name: "repo".to_string(),
            branch: "main".to_string(),
            enabled: true,
        }
    }

    /// `skill-backups/` 中各备份的 `sourcePath`（排序后）
    fn backup_sources() -> Vec<String> {
        let backup_dir = get_app_config_dir().join("skill-backups");
        let mut sources: Vec<String> = fs::read_dir(&backup_dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| {
                        let meta: SkillBackupMetadata = serde_json::from_str(
                            &fs::read_to_string(e.path().join("meta.json")).expect("meta"),
                        )
                        .expect("parse meta");
                        meta.source_path
                    })
                    .collect()
            })
            .unwrap_or_default();
        sources.sort();
        sources
    }

    /// 切换同步方式，drop 时恢复
    struct SyncMethodGuard(Option<crate::settings::AppSettings>);

    impl SyncMethodGuard {
        fn set(method: SyncMethod) -> Self {
            let (previous, _) = crate::settings::update_settings_with(|cur| {
                let mut next = cur.clone();
                next.skill_sync_method = method;
                next
            })
            .expect("set sync method");
            Self(Some(previous))
        }
    }

    impl Drop for SyncMethodGuard {
        fn drop(&mut self) {
            if let Some(previous) = self.0.take() {
                let _ = crate::settings::update_settings(previous);
            }
        }
    }

    #[test]
    #[serial_test::serial]
    fn update_does_not_back_up_unedited_legacy_app_copies() {
        let home = TestHome::new();
        let _sync = SyncMethodGuard::set(SyncMethod::Copy);
        let (db, skill, installed, entries) = installed_skill_with_legacy_copies(&home);

        let updated =
            SkillService::apply_downloaded_update(&db, &skill, &owner_repo(), downloaded_foo_v2())
                .expect("update succeeds");

        let sources = backup_sources();
        assert_eq!(
            sources,
            vec![installed.to_string_lossy().to_string()],
            "only the SSOT backup is expected; unedited legacy app copies must not be backed up"
        );

        let v2_hash = SkillService::compute_dir_hash(&installed).expect("hash v2");
        assert_eq!(updated.content_hash.as_deref(), Some(v2_hash.as_str()));
        for entry in &entries {
            assert_eq!(
                fs::read_to_string(entry.join("prompt.md")).expect("read"),
                "v2",
                "{} must hold the new version",
                entry.display()
            );
            assert_eq!(
                fs::read_to_string(entry.join(COPY_MARKER_FILE)).expect("marker"),
                v2_hash,
                "{} must be a marked copy of v2",
                entry.display()
            );
        }
    }

    #[test]
    #[serial_test::serial]
    fn update_still_backs_up_edited_legacy_app_copy() {
        let home = TestHome::new();
        let _sync = SyncMethodGuard::set(SyncMethod::Copy);
        let (db, skill, installed, entries) = installed_skill_with_legacy_copies(&home);

        // Claude 中的无标记副本被用户改过；Codex 中的未修改
        let edited = &entries[0];
        fs::write(edited.join("prompt.md"), "user edit").expect("edit");

        SkillService::apply_downloaded_update(&db, &skill, &owner_repo(), downloaded_foo_v2())
            .expect("update succeeds");

        let mut expected = vec![
            installed.to_string_lossy().to_string(),
            edited.to_string_lossy().to_string(),
        ];
        expected.sort();
        assert_eq!(
            backup_sources(),
            expected,
            "the SSOT and the edited copy are backed up, the unedited copy is not"
        );
        for entry in &entries {
            assert_eq!(
                fs::read_to_string(entry.join("prompt.md")).expect("read"),
                "v2"
            );
        }
    }
}

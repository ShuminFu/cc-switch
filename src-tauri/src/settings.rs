use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock, RwLockWriteGuard};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::skill::{SkillStorageLocation, SyncMethod};

/// 自定义端点配置（历史兼容，实际存储在 provider.meta.custom_endpoints）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomEndpoint {
    pub url: String,
    pub added_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<i64>,
}

fn default_true() -> bool {
    true
}

/// 主页面显示的应用配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisibleApps {
    #[serde(default = "default_true")]
    pub claude: bool,
    #[serde(
        rename = "claude-desktop",
        alias = "claudeDesktop",
        alias = "claude_desktop",
        default = "default_true"
    )]
    pub claude_desktop: bool,
    #[serde(default = "default_true")]
    pub codex: bool,
    #[serde(default = "default_true")]
    pub gemini: bool,
    #[serde(default = "default_true")]
    pub grokbuild: bool,
    #[serde(default = "default_true")]
    pub opencode: bool,
    #[serde(default = "default_true")]
    pub openclaw: bool,
    #[serde(default)]
    pub hermes: bool,
}

impl Default for VisibleApps {
    fn default() -> Self {
        Self {
            claude: true,
            claude_desktop: true,
            codex: true,
            gemini: true,
            grokbuild: true,
            opencode: true,
            openclaw: true,
            hermes: false, // 默认不显示，需用户手动启用
        }
    }
}

impl VisibleApps {
    /// Check if the specified app is visible
    pub fn is_visible(&self, app: &AppType) -> bool {
        match app {
            AppType::Claude => self.claude,
            AppType::ClaudeDesktop => self.claude_desktop,
            AppType::Codex => self.codex,
            AppType::Gemini => self.gemini,
            AppType::GrokBuild => self.grokbuild,
            AppType::OpenCode => self.opencode,
            AppType::OpenClaw => self.openclaw,
            AppType::Hermes => self.hermes,
        }
    }
}

/// WebDAV 同步状态（持久化同步进度信息）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_remote_etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_local_manifest_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_remote_manifest_hash: Option<String>,
}

fn default_remote_root() -> String {
    "cc-switch-sync".to_string()
}
fn default_profile() -> String {
    "default".to_string()
}

/// WebDAV 同步设置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_remote_root")]
    pub remote_root: String,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default)]
    pub status: WebDavSyncStatus,
}

impl Default for WebDavSyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_sync: false,
            base_url: String::new(),
            username: String::new(),
            password: String::new(),
            remote_root: default_remote_root(),
            profile: default_profile(),
            status: WebDavSyncStatus::default(),
        }
    }
}

impl WebDavSyncSettings {
    pub fn validate(&self) -> Result<(), crate::error::AppError> {
        if self.base_url.trim().is_empty() {
            return Err(crate::error::AppError::localized(
                "webdav.base_url.required",
                "WebDAV 地址不能为空",
                "WebDAV URL is required.",
            ));
        }
        if self.username.trim().is_empty() {
            return Err(crate::error::AppError::localized(
                "webdav.username.required",
                "WebDAV 用户名不能为空",
                "WebDAV username is required.",
            ));
        }
        Ok(())
    }

    pub fn normalize(&mut self) {
        self.base_url = self.base_url.trim().to_string();
        self.username = self.username.trim().to_string();
        self.remote_root = self.remote_root.trim().to_string();
        self.profile = self.profile.trim().to_string();
        if self.remote_root.is_empty() {
            self.remote_root = default_remote_root();
        }
        if self.profile.is_empty() {
            self.profile = default_profile();
        }
    }

    /// Returns true if all credential fields are blank (no config to persist).
    fn is_empty(&self) -> bool {
        self.base_url.is_empty() && self.username.is_empty() && self.password.is_empty()
    }
}

/// S3 同步设置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct S3SyncSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub access_key_id: String,
    #[serde(default)]
    pub secret_access_key: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default = "default_remote_root")]
    pub remote_root: String,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default)]
    pub status: WebDavSyncStatus,
}

impl Default for S3SyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_sync: false,
            region: String::new(),
            bucket: String::new(),
            access_key_id: String::new(),
            secret_access_key: String::new(),
            endpoint: String::new(),
            remote_root: default_remote_root(),
            profile: default_profile(),
            status: WebDavSyncStatus::default(),
        }
    }
}

impl S3SyncSettings {
    pub fn validate(&self) -> Result<(), crate::error::AppError> {
        if self.bucket.trim().is_empty() {
            return Err(crate::error::AppError::localized(
                "s3.bucket.required",
                "S3 存储桶不能为空",
                "S3 bucket is required.",
            ));
        }
        if self.region.trim().is_empty() {
            return Err(crate::error::AppError::localized(
                "s3.region.required",
                "S3 区域不能为空",
                "S3 region is required.",
            ));
        }
        if self.access_key_id.trim().is_empty() {
            return Err(crate::error::AppError::localized(
                "s3.access_key_id.required",
                "S3 Access Key ID 不能为空",
                "S3 Access Key ID is required.",
            ));
        }
        if self.secret_access_key.trim().is_empty() {
            return Err(crate::error::AppError::localized(
                "s3.secret_access_key.required",
                "S3 Secret Access Key 不能为空",
                "S3 Secret Access Key is required.",
            ));
        }
        Ok(())
    }

    pub fn normalize(&mut self) {
        self.region = self.region.trim().to_string();
        self.bucket = self.bucket.trim().to_string();
        self.access_key_id = self.access_key_id.trim().to_string();
        self.endpoint = self.endpoint.trim().to_string();
        self.remote_root = self.remote_root.trim().to_string();
        self.profile = self.profile.trim().to_string();
        if self.remote_root.is_empty() {
            self.remote_root = default_remote_root();
        }
        if self.profile.is_empty() {
            self.profile = default_profile();
        }
    }

    /// Returns true if all credential fields are blank (no config to persist).
    fn is_empty(&self) -> bool {
        self.bucket.is_empty()
            && self.region.is_empty()
            && self.access_key_id.is_empty()
            && self.secret_access_key.is_empty()
    }
}

/// 本机自动迁移状态。
///
/// 这里记录的是本机启动时执行过的一次性迁移；标记不随数据库同步。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalMigrations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_third_party_history_provider_bucket_v1:
        Option<CodexThirdPartyHistoryProviderBucketMigration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_provider_template_v1: Option<CodexProviderTemplateMigration>,
    /// 统一会话开关的官方历史迁移标记。开关关闭时会被清除，
    /// 这样重新开启能把"关闭期间"落入 openai 桶的官方会话补迁进来。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_official_history_unify_v1: Option<CodexOfficialHistoryUnifyMigration>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexThirdPartyHistoryProviderBucketMigration {
    pub completed_at: String,
    pub target_provider_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_provider_ids: Vec<String>,
    #[serde(default)]
    pub migrated_jsonl_files: usize,
    #[serde(default)]
    pub migrated_state_rows: usize,
    #[serde(default)]
    pub scanned_history_files: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexProviderTemplateMigration {
    pub completed_at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub migrated_provider_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexOfficialHistoryUnifyMigration {
    pub completed_at: String,
    pub target_provider_id: String,
    #[serde(default)]
    pub migrated_jsonl_files: usize,
    #[serde(default)]
    pub migrated_state_rows: usize,
    /// 迁移时的规范化 Codex 目录。标记只对同一目录生效：
    /// 切换 codex_config_dir 后旧标记不会挡住新目录的迁移。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_config_dir: Option<String>,
}

/// 应用设置结构
///
/// 存储设备级别设置，保存在本地 `~/.cc-switch/settings.json`，不随数据库同步。
/// 这确保了云同步场景下多设备可以独立运作。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    // ===== 设备级 UI 设置 =====
    #[serde(default = "default_show_in_tray")]
    pub show_in_tray: bool,
    #[serde(default = "default_minimize_to_tray_on_close")]
    pub minimize_to_tray_on_close: bool,
    /// 关闭到托盘（及静默启动）时进入轻量模式：销毁主窗口 WebView 以释放内存（默认关闭）
    #[serde(default)]
    pub lightweight_on_close: bool,
    #[serde(default)]
    pub use_app_window_controls: bool,
    /// 是否启用 Claude 插件联动
    #[serde(default)]
    pub enable_claude_plugin_integration: bool,
    /// 是否跳过 Claude Code 初次安装确认
    #[serde(default)]
    pub skip_claude_onboarding: bool,
    /// 是否开机自启
    #[serde(default)]
    pub launch_on_startup: bool,
    /// 静默启动（程序启动时不显示主窗口，仅托盘运行）
    #[serde(default)]
    pub silent_startup: bool,
    /// 是否在主页面启用本地代理功能（默认关闭）
    #[serde(default)]
    pub enable_local_proxy: bool,
    /// User has confirmed the local proxy first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_confirmed: Option<bool>,
    /// User has confirmed the usage query first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_confirmed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_dashboard_refresh_interval_ms: Option<u32>,
    /// Whether to show the failover toggle independently on the main page
    #[serde(default)]
    pub enable_failover_toggle: bool,
    /// Whether to show the project profile switcher on the main page header
    #[serde(default = "default_show_profile_switcher")]
    pub show_profile_switcher: bool,
    /// Keep Codex ChatGPT login material in auth.json when switching to third-party providers.
    /// Opt-in: defaults to false so third-party switches cleanly overwrite auth.json.
    #[serde(default)]
    pub preserve_codex_official_auth_on_switch: bool,
    /// Run official Codex providers under the shared "custom" model_provider id
    /// so official sessions share one resume-history bucket with third-party
    /// providers. Opt-in: defaults to false.
    #[serde(default)]
    pub unify_codex_session_history: bool,
    /// User opted in (via the enable dialog checkbox) to migrate existing
    /// official sessions ("openai" bucket) into the shared bucket. Persisted so
    /// a failed migration retries at startup; cleared when the toggle turns off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unify_codex_migrate_existing: Option<bool>,
    /// User has confirmed the failover toggle first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failover_confirmed: Option<bool>,
    /// User has confirmed the first-run welcome notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_run_notice_confirmed: Option<bool>,
    /// User has confirmed the common config first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common_config_confirmed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,

    // ===== 主页面显示的应用 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_apps: Option<VisibleApps>,

    // ===== 设备级目录覆盖 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemini_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grok_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencode_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openclaw_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hermes_config_dir: Option<String>,

    // ===== 当前供应商 ID（设备级）=====
    /// 当前 Claude 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_claude: Option<String>,
    /// 当前 Claude Desktop 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_claude_desktop: Option<String>,
    /// 当前 Codex 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_codex: Option<String>,
    /// 当前 Gemini 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_gemini: Option<String>,
    /// 当前 Grok Build 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_grokbuild: Option<String>,
    /// 当前 OpenCode 供应商 ID（本地存储，对 OpenCode 可能无意义，但保持结构一致）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_opencode: Option<String>,
    /// 当前 OpenClaw 供应商 ID（本地存储，对 OpenClaw 可能无意义，但保持结构一致）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_openclaw: Option<String>,
    /// 当前 Hermes 供应商 ID（本地存储，保持结构一致）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_provider_hermes: Option<String>,

    // ===== Skill 同步设置 =====
    /// Skill 同步方式：auto（默认，优先 symlink）、symlink、copy
    #[serde(default)]
    pub skill_sync_method: SyncMethod,
    /// Skill 存储位置：cc_switch（默认）或 unified（~/.agents/skills/）
    #[serde(default)]
    pub skill_storage_location: SkillStorageLocation,

    // ===== WebDAV 同步设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webdav_sync: Option<WebDavSyncSettings>,

    // ===== S3 同步设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s3_sync: Option<S3SyncSettings>,

    // ===== WebDAV 备份设置（旧版，保留向后兼容）=====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webdav_backup: Option<serde_json::Value>,

    // ===== 备份策略设置 =====
    /// Auto-backup interval in hours (default 24, 0 = disabled)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_interval_hours: Option<u32>,
    /// Maximum number of backup files to retain (default 10)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_retain_count: Option<u32>,
    /// Days of per-request usage logs to keep before they are summarized into
    /// daily rollups (default 30, clamped to 30..=365)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_log_retain_days: Option<u32>,

    // ===== 终端设置 =====
    /// 首选终端应用（可选，默认使用系统默认终端）
    /// - macOS: "terminal" | "iterm2" | "warp" | "alacritty" | "kitty" | "ghostty" | "wezterm" | "kaku"
    /// - Windows: "cmd" | "powershell" | "wt" (Windows Terminal)
    /// - Linux: "gnome-terminal" | "konsole" | "xfce4-terminal" | "alacritty" | "kitty" | "ghostty"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_terminal: Option<String>,

    // ===== 本机自动迁移状态 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_migrations: Option<LocalMigrations>,
}

fn default_show_in_tray() -> bool {
    true
}

fn default_minimize_to_tray_on_close() -> bool {
    true
}

fn default_show_profile_switcher() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            show_in_tray: true,
            minimize_to_tray_on_close: true,
            lightweight_on_close: false,
            use_app_window_controls: false,
            enable_claude_plugin_integration: false,
            skip_claude_onboarding: false,
            launch_on_startup: false,
            silent_startup: false,
            enable_local_proxy: false,
            proxy_confirmed: None,
            usage_confirmed: None,
            usage_dashboard_refresh_interval_ms: None,
            enable_failover_toggle: false,
            show_profile_switcher: true,
            preserve_codex_official_auth_on_switch: false,
            unify_codex_session_history: false,
            unify_codex_migrate_existing: None,
            failover_confirmed: None,
            first_run_notice_confirmed: None,
            common_config_confirmed: None,
            language: None,
            visible_apps: None,
            claude_config_dir: None,
            codex_config_dir: None,
            gemini_config_dir: None,
            grok_config_dir: None,
            opencode_config_dir: None,
            openclaw_config_dir: None,
            hermes_config_dir: None,
            current_provider_claude: None,
            current_provider_claude_desktop: None,
            current_provider_codex: None,
            current_provider_gemini: None,
            current_provider_grokbuild: None,
            current_provider_opencode: None,
            current_provider_openclaw: None,
            current_provider_hermes: None,
            skill_sync_method: SyncMethod::default(),
            skill_storage_location: SkillStorageLocation::default(),
            webdav_sync: None,
            s3_sync: None,
            webdav_backup: None,
            backup_interval_hours: None,
            backup_retain_count: None,
            usage_log_retain_days: None,
            preferred_terminal: None,
            local_migrations: None,
        }
    }
}

impl AppSettings {
    fn settings_path() -> Option<PathBuf> {
        // settings.json 保留用于旧版本迁移和无数据库场景
        Some(
            crate::config::get_home_dir()
                .join(".cc-switch")
                .join("settings.json"),
        )
    }

    fn normalize_paths(&mut self) {
        self.claude_config_dir = self
            .claude_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.codex_config_dir = self
            .codex_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.gemini_config_dir = self
            .gemini_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.grok_config_dir = self
            .grok_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.opencode_config_dir = self
            .opencode_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.openclaw_config_dir = self
            .openclaw_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.hermes_config_dir = self
            .hermes_config_dir
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.language = self
            .language
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| matches!(*s, "en" | "zh" | "zh-TW" | "ja"))
            .map(|s| s.to_string());

        if let Some(sync) = &mut self.webdav_sync {
            sync.normalize();
            if sync.is_empty() {
                self.webdav_sync = None;
            }
        }

        if let Some(s3) = &mut self.s3_sync {
            s3.normalize();
            if s3.is_empty() {
                self.s3_sync = None;
            }
        }
    }

    fn load_from_file() -> Self {
        let Some(path) = Self::settings_path() else {
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    /// 从指定路径加载设置（不触碰全局缓存）。
    ///
    /// 文件不存在或不可读时返回默认值。解析失败时不整体回退默认值：先把原文件
    /// 原样隔离为 `settings.json.corrupt-<时间戳>`，再逐个顶层字段探测，只把无法
    /// 解析的字段重置为默认值（如降级后遇到新版本写入的枚举值），其余设置照常保留。
    fn load_from_path(path: &Path) -> Self {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                if err.kind() != std::io::ErrorKind::NotFound {
                    log::warn!(
                        "读取设置文件失败，将使用默认设置。路径: {}, 错误: {}",
                        path.display(),
                        err
                    );
                }
                return Self::default();
            }
        };

        let mut settings = match serde_json::from_slice::<AppSettings>(&bytes) {
            Ok(settings) => settings,
            Err(err) => {
                log::warn!(
                    "解析设置文件失败，将逐字段恢复。路径: {}, 错误: {}",
                    path.display(),
                    err
                );
                Self::recover_from_invalid(path, &bytes)
            }
        };
        settings.normalize_paths();
        settings
    }

    /// 严格解析失败后的恢复：隔离原文件，保留所有能单独解析的顶层字段。
    ///
    /// 依赖每个字段都有 `#[serde(default)]`，因此单字段对象能否解析即代表该字段
    /// 是否有效。
    fn recover_from_invalid(path: &Path, bytes: &[u8]) -> Self {
        if bytes.iter().all(u8::is_ascii_whitespace) {
            log::warn!("设置文件为空，将使用默认设置: {}", path.display());
            return Self::default();
        }

        quarantine_settings_file(path, bytes);

        let object = match serde_json::from_slice::<serde_json::Value>(bytes) {
            Ok(serde_json::Value::Object(object)) => object,
            Ok(_) => {
                log::warn!("设置文件根节点不是 JSON 对象，将使用默认设置");
                return Self::default();
            }
            Err(err) => {
                log::warn!("设置文件不是有效的 JSON，将使用默认设置: {err}");
                return Self::default();
            }
        };

        let mut kept = serde_json::Map::new();
        for (key, value) in object {
            let probe = serde_json::Value::Object(serde_json::Map::from_iter([(
                key.clone(),
                value.clone(),
            )]));
            match serde_json::from_value::<AppSettings>(probe) {
                Ok(_) => {
                    kept.insert(key, value);
                }
                Err(err) => log::warn!("设置项 `{key}` 无法解析，已重置为默认值: {err}"),
            }
        }

        serde_json::from_value(serde_json::Value::Object(kept)).unwrap_or_else(|err| {
            log::warn!("恢复设置文件失败，将使用默认设置: {err}");
            Self::default()
        })
    }
}

/// 隔离文件名冲突（同一秒内多次隔离）时追加 `-N` 的最大尝试次数
const MAX_QUARANTINE_ATTEMPTS: usize = 100;

/// 把无法完整解析的设置文件原样另存为同目录下的 `<文件名>.corrupt-<时间戳>`，
/// 防止随后的保存用默认值覆盖用户数据。副本含同步凭据，unix 下权限为 0600。
/// 任何失败只记日志，不影响加载。
///
/// 损坏文件在下一次保存前不会被改写，每次启动/重载都会走到这里；已有内容完全
/// 相同的副本时不再另存，避免同一份含凭据的内容不断堆积。
fn quarantine_settings_file(path: &Path, bytes: &[u8]) {
    let (Some(parent), Some(file_name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let prefix = format!("{}.corrupt-", file_name.to_string_lossy());
    if let Some(existing) = find_identical_quarantine_copy(parent, &prefix, bytes) {
        log::warn!("原设置文件已另存为 {}，不再重复另存", existing.display());
        return;
    }
    let base = format!("{prefix}{}", chrono::Local::now().format("%Y%m%d%H%M%S"));

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    for attempt in 0..MAX_QUARANTINE_ATTEMPTS {
        let candidate = if attempt == 0 {
            parent.join(&base)
        } else {
            parent.join(format!("{base}-{attempt}"))
        };
        match options.open(&candidate) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    log::warn!("另存损坏的设置文件失败: {}: {err}", candidate.display());
                    drop(file);
                    let _ = fs::remove_file(&candidate);
                } else {
                    log::warn!("已将原设置文件另存为 {}", candidate.display());
                }
                return;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                log::warn!("另存损坏的设置文件失败: {}: {err}", candidate.display());
                return;
            }
        }
    }
    log::warn!("另存损坏的设置文件失败：{base} 的候选文件名均已存在");
}

/// 查找目录中内容与 `bytes` 完全相同的隔离副本（文件名以 `prefix` 开头的普通文件）。
fn find_identical_quarantine_copy(parent: &Path, prefix: &str, bytes: &[u8]) -> Option<PathBuf> {
    fs::read_dir(parent)
        .ok()?
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(prefix))
                && entry
                    .metadata()
                    .is_ok_and(|meta| meta.is_file() && meta.len() == bytes.len() as u64)
                && fs::read(entry.path()).is_ok_and(|existing| existing == bytes)
        })
        .map(|entry| entry.path())
}

fn save_settings_file(settings: &AppSettings) -> Result<(), AppError> {
    let Some(path) = AppSettings::settings_path() else {
        return Err(AppError::Config("无法获取用户主目录".to_string()));
    };
    save_settings_to_path(&path, settings)
}

/// 原子写入设置文件（临时文件 + rename）。文件含同步凭据，unix 下无论原文件
/// 权限如何，写入后均为 0600。
fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), AppError> {
    let mut normalized = settings.clone();
    normalized.normalize_paths();
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_private(path, json.as_bytes())
}

static SETTINGS_STORE: OnceLock<RwLock<AppSettings>> = OnceLock::new();

fn settings_store() -> &'static RwLock<AppSettings> {
    SETTINGS_STORE.get_or_init(|| RwLock::new(AppSettings::load_from_file()))
}

fn resolve_override_path(raw: &str) -> PathBuf {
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

pub fn get_settings() -> AppSettings {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .clone()
}

pub fn get_settings_for_frontend() -> AppSettings {
    let mut settings = get_settings();
    if let Some(sync) = &mut settings.webdav_sync {
        sync.password.clear();
    }
    if let Some(s3) = &mut settings.s3_sync {
        s3.secret_access_key.clear();
    }
    settings.webdav_backup = None;
    settings
}

fn write_settings_store() -> RwLockWriteGuard<'static, AppSettings> {
    settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    })
}

/// 用新设置整体替换（持写锁完成保存与替换）。
pub fn update_settings(new_settings: AppSettings) -> Result<(), AppError> {
    update_settings_with(|_| new_settings).map(|_| ())
}

/// 在同一次写锁内完成"读取当前设置 → 计算新设置 → 保存 → 替换缓存"，
/// 与切换供应商、同步状态写入等后台写入串行，避免基于旧快照合并导致的丢失更新。
///
/// 返回 `(previous, saved)`：修改前的设置与实际保存（已规范化）的设置。
///
/// 闭包在写锁内执行，只能基于传入的设置做纯计算：不得调用 `get_settings`
/// 等任何读写设置缓存的函数，否则会死锁。
pub fn update_settings_with<F>(f: F) -> Result<(AppSettings, AppSettings), AppError>
where
    F: FnOnce(&AppSettings) -> AppSettings,
{
    let mut guard = write_settings_store();
    let mut next = f(&guard);
    next.normalize_paths();
    save_settings_file(&next)?;
    let previous = std::mem::replace(&mut *guard, next.clone());
    Ok((previous, next))
}

fn mutate_settings<F>(mutator: F) -> Result<(), AppError>
where
    F: FnOnce(&mut AppSettings),
{
    let mut guard = write_settings_store();
    let mut next = guard.clone();
    mutator(&mut next);
    next.normalize_paths();
    save_settings_file(&next)?;
    *guard = next;
    Ok(())
}

pub fn is_codex_third_party_history_provider_bucket_migrated() -> bool {
    get_settings()
        .local_migrations
        .as_ref()
        .and_then(|migrations| {
            migrations
                .codex_third_party_history_provider_bucket_v1
                .as_ref()
        })
        .is_some_and(|m| m.scanned_history_files)
}

pub fn mark_codex_third_party_history_provider_bucket_migrated(
    migration: CodexThirdPartyHistoryProviderBucketMigration,
) -> Result<(), AppError> {
    mutate_settings(|settings| {
        let migrations = settings
            .local_migrations
            .get_or_insert_with(Default::default);
        migrations.codex_third_party_history_provider_bucket_v1 = Some(migration);
    })
}

pub fn is_codex_provider_template_migrated() -> bool {
    get_settings()
        .local_migrations
        .as_ref()
        .and_then(|migrations| migrations.codex_provider_template_v1.as_ref())
        .is_some()
}

pub fn mark_codex_provider_template_migrated(
    migration: CodexProviderTemplateMigration,
) -> Result<(), AppError> {
    mutate_settings(|settings| {
        let migrations = settings
            .local_migrations
            .get_or_insert_with(Default::default);
        migrations.codex_provider_template_v1 = Some(migration);
    })
}

/// 统一会话迁移标记是否覆盖指定目录。标记里没记目录（不应出现的旧格式）
/// 视为不匹配——重跑迁移是幂等的，宁可重迁也不漏迁。
pub fn is_codex_official_history_unify_migrated_for_dir(codex_dir: &str) -> bool {
    get_settings()
        .local_migrations
        .as_ref()
        .and_then(|migrations| migrations.codex_official_history_unify_v1.as_ref())
        .is_some_and(|migration| migration.codex_config_dir.as_deref() == Some(codex_dir))
}

/// 条件写入迁移完成标记：仅当此刻开关仍开启且迁移意愿仍在时才写。
/// 检查与写入在 settings 写锁内原子完成，与关闭开关路径
/// （`update_settings` / 清标记）串行，消除"迁移线程复查开关后、写标记前
/// 用户恰好关闭开关"的竞态窗口。返回是否实际写入。
pub fn mark_codex_official_history_unify_migrated_if_enabled(
    migration: CodexOfficialHistoryUnifyMigration,
) -> Result<bool, AppError> {
    let mut written = false;
    mutate_settings(|settings| {
        if settings.unify_codex_session_history
            && settings.unify_codex_migrate_existing.unwrap_or(false)
        {
            settings
                .local_migrations
                .get_or_insert_with(Default::default)
                .codex_official_history_unify_v1 = Some(migration);
            written = true;
        }
    })?;
    Ok(written)
}

pub fn clear_codex_official_history_unify_migration() -> Result<(), AppError> {
    mutate_settings(|settings| {
        if let Some(migrations) = settings.local_migrations.as_mut() {
            migrations.codex_official_history_unify_v1 = None;
        }
    })
}

pub fn unify_codex_migrate_existing_requested() -> bool {
    get_settings().unify_codex_migrate_existing.unwrap_or(false)
}

pub fn clear_codex_unify_migrate_existing() -> Result<(), AppError> {
    mutate_settings(|settings| {
        settings.unify_codex_migrate_existing = None;
    })
}

/// 从文件重新加载设置到内存缓存
/// 用于导入配置等场景，确保内存缓存与文件同步
pub fn reload_settings() -> Result<(), AppError> {
    let fresh_settings = AppSettings::load_from_file();
    *write_settings_store() = fresh_settings;
    Ok(())
}

pub fn get_claude_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .claude_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_codex_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .codex_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_gemini_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .gemini_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_grok_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .grok_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_opencode_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .opencode_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_openclaw_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .openclaw_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_hermes_override_dir() -> Option<PathBuf> {
    let settings = settings_store().read().ok()?;
    settings
        .hermes_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn preserve_codex_official_auth_on_switch() -> bool {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .preserve_codex_official_auth_on_switch
}

pub fn unify_codex_session_history() -> bool {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .unify_codex_session_history
}

// ===== 当前供应商管理函数 =====

/// 获取指定应用类型的当前供应商 ID（从本地 settings 读取）
///
/// 这是设备级别的设置，不随数据库同步。
/// 如果本地没有设置，调用者应该 fallback 到数据库的 `is_current` 字段。
pub fn get_current_provider(app_type: &AppType) -> Option<String> {
    let settings = settings_store().read().ok()?;
    match app_type {
        AppType::Claude => settings.current_provider_claude.clone(),
        AppType::ClaudeDesktop => settings.current_provider_claude_desktop.clone(),
        AppType::Codex => settings.current_provider_codex.clone(),
        AppType::Gemini => settings.current_provider_gemini.clone(),
        AppType::GrokBuild => settings.current_provider_grokbuild.clone(),
        AppType::OpenCode => settings.current_provider_opencode.clone(),
        AppType::OpenClaw => settings.current_provider_openclaw.clone(),
        AppType::Hermes => settings.current_provider_hermes.clone(),
    }
}

/// 设置指定应用类型的当前供应商 ID（保存到本地 settings）
///
/// 这是设备级别的设置，不随数据库同步。
/// 传入 `None` 会清除当前供应商设置。
pub fn set_current_provider(app_type: &AppType, id: Option<&str>) -> Result<(), AppError> {
    let id_owned = id.map(|s| s.to_string());
    mutate_settings(|settings| match app_type {
        AppType::Claude => settings.current_provider_claude = id_owned.clone(),
        AppType::ClaudeDesktop => settings.current_provider_claude_desktop = id_owned.clone(),
        AppType::Codex => settings.current_provider_codex = id_owned.clone(),
        AppType::Gemini => settings.current_provider_gemini = id_owned.clone(),
        AppType::GrokBuild => settings.current_provider_grokbuild = id_owned.clone(),
        AppType::OpenCode => settings.current_provider_opencode = id_owned.clone(),
        AppType::OpenClaw => settings.current_provider_openclaw = id_owned.clone(),
        AppType::Hermes => settings.current_provider_hermes = id_owned.clone(),
    })
}

/// 获取有效的当前供应商 ID（验证存在性）
///
/// 逻辑：
/// 1. 从本地 settings 读取当前供应商 ID
/// 2. 验证该 ID 在数据库中存在
/// 3. 如果不存在则清理本地 settings，fallback 到数据库的 is_current
///
/// 这确保了返回的 ID 一定是有效的（在数据库中存在）。
/// 多设备云同步场景下，配置导入后本地 ID 可能失效，此函数会自动修复。
pub fn get_effective_current_provider(
    db: &crate::database::Database,
    app_type: &AppType,
) -> Result<Option<String>, AppError> {
    // 1. 从本地 settings 读取
    if let Some(local_id) = get_current_provider(app_type) {
        // 2. 验证该 ID 在数据库中存在（主键探测，避免每次加载全部供应商）
        if db.provider_exists(app_type.as_str(), &local_id)? {
            // 存在，直接返回
            return Ok(Some(local_id));
        }

        // 3. 不存在，清理本地 settings
        log::warn!(
            "本地 settings 中的供应商 {} ({}) 在数据库中不存在，将清理并 fallback 到数据库",
            local_id,
            app_type.as_str()
        );
        let _ = set_current_provider(app_type, None);
    }

    // Fallback 到数据库的 is_current
    db.get_current_provider(app_type.as_str())
}

// ===== Skill 同步方式管理函数 =====

/// 获取 Skill 同步方式配置
pub fn get_skill_sync_method() -> SyncMethod {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .skill_sync_method
}

// ===== Skill 存储位置管理函数 =====

/// 获取 Skill 存储位置配置
pub fn get_skill_storage_location() -> SkillStorageLocation {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .skill_storage_location
}

/// 设置 Skill 存储位置
pub fn set_skill_storage_location(location: SkillStorageLocation) -> Result<(), AppError> {
    mutate_settings(|s| {
        s.skill_storage_location = location;
    })
}

// ===== 备份策略管理函数 =====

/// Get the effective auto-backup interval in hours (default 24)
pub fn effective_backup_interval_hours() -> u32 {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .backup_interval_hours
        .unwrap_or(24)
}

/// Get the effective backup retain count (default 10, minimum 1)
pub fn effective_backup_retain_count() -> usize {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .backup_retain_count
        .map(|n| (n as usize).max(1))
        .unwrap_or(10)
}

/// Default number of days detailed request logs are kept before rollup.
const DEFAULT_USAGE_LOG_RETAIN_DAYS: i64 = 30;
/// Upper bound for the detailed request log retention.
const MAX_USAGE_LOG_RETAIN_DAYS: i64 = 365;

/// The lower bound equals the default so the 30-day dashboard range always
/// has full per-request detail.
fn clamp_usage_log_retain_days(days: Option<u32>) -> i64 {
    days.map_or(DEFAULT_USAGE_LOG_RETAIN_DAYS, |d| {
        i64::from(d).clamp(DEFAULT_USAGE_LOG_RETAIN_DAYS, MAX_USAGE_LOG_RETAIN_DAYS)
    })
}

/// Get the effective detailed request log retention in days (default 30, clamped to 30..=365)
pub fn effective_usage_log_retain_days() -> i64 {
    clamp_usage_log_retain_days(
        settings_store()
            .read()
            .unwrap_or_else(|e| {
                log::warn!("设置锁已毒化，使用恢复值: {e}");
                e.into_inner()
            })
            .usage_log_retain_days,
    )
}

// ===== 终端设置管理函数 =====

/// 获取首选终端应用
pub fn get_preferred_terminal() -> Option<String> {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .preferred_terminal
        .clone()
}

// ===== WebDAV 同步设置管理函数 =====

/// 获取 WebDAV 同步设置
pub fn get_webdav_sync_settings() -> Option<WebDavSyncSettings> {
    settings_store().read().ok()?.webdav_sync.clone()
}

/// 保存 WebDAV 同步设置
pub fn set_webdav_sync_settings(settings: Option<WebDavSyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.webdav_sync = settings;
    })
}

/// 仅更新 WebDAV 同步状态，避免覆写 credentials/root/profile 等字段
pub fn update_webdav_sync_status(status: WebDavSyncStatus) -> Result<(), AppError> {
    mutate_settings(|current| {
        if let Some(sync) = current.webdav_sync.as_mut() {
            sync.status = status;
        }
    })
}

/// 仅记录 WebDAV 同步错误，保留已存储状态中的其他字段（如另一次同步刚写入的远端哈希）
pub fn update_webdav_sync_error(message: String, source: &str) -> Result<(), AppError> {
    mutate_settings(|current| {
        if let Some(sync) = current.webdav_sync.as_mut() {
            sync.status.last_error = Some(message);
            sync.status.last_error_source = Some(source.to_string());
        }
    })
}

// ===== S3 同步设置管理函数 =====

pub fn get_s3_sync_settings() -> Option<S3SyncSettings> {
    settings_store().read().ok()?.s3_sync.clone()
}

pub fn set_s3_sync_settings(settings: Option<S3SyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.s3_sync = settings;
    })
}

pub fn update_s3_sync_status(status: WebDavSyncStatus) -> Result<(), AppError> {
    mutate_settings(|current| {
        if let Some(s3) = current.s3_sync.as_mut() {
            s3.status = status;
        }
    })
}

/// 仅记录 S3 同步错误，保留已存储状态中的其他字段（如另一次同步刚写入的远端哈希）
pub fn update_s3_sync_error(message: String, source: &str) -> Result<(), AppError> {
    mutate_settings(|current| {
        if let Some(s3) = current.s3_sync.as_mut() {
            s3.status.last_error = Some(message);
            s3.status.last_error_source = Some(source.to_string());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;

    #[test]
    fn visible_apps_old_settings_default_claude_desktop_visible() {
        let visible: VisibleApps = serde_json::from_value(serde_json::json!({
            "claude": true,
            "codex": true,
            "gemini": true,
            "opencode": true,
            "openclaw": true,
            "hermes": true
        }))
        .expect("visible apps");

        assert!(visible.is_visible(&AppType::ClaudeDesktop));
    }

    #[test]
    fn visible_apps_accepts_claude_desktop_aliases() {
        let visible: VisibleApps = serde_json::from_value(serde_json::json!({
            "claude": true,
            "claudeDesktop": false,
            "codex": true,
            "gemini": true,
            "opencode": true,
            "openclaw": true,
            "hermes": true
        }))
        .expect("visible apps");

        assert!(!visible.is_visible(&AppType::ClaudeDesktop));
    }

    /// Points the settings file at a temp home and restores the previous settings and
    /// `CC_SWITCH_TEST_HOME` on drop.
    struct TempSettingsHome {
        _dir: tempfile::TempDir,
        previous_test_home: Option<std::ffi::OsString>,
        previous_settings: AppSettings,
    }

    impl TempSettingsHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let previous_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self {
                _dir: dir,
                previous_test_home,
                previous_settings: get_settings(),
            }
        }
    }

    impl Drop for TempSettingsHome {
        fn drop(&mut self) {
            let _ = update_settings(self.previous_settings.clone());
            match &self.previous_test_home {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[test]
    #[serial_test::serial]
    fn effective_current_clears_unknown_local_id_and_falls_back_to_db() {
        let _home = TempSettingsHome::new();
        let db = crate::database::Database::memory().expect("memory db");
        for (app, id) in [
            ("claude", "db-current"),
            ("claude", "local-valid"),
            ("codex", "codex-only"),
        ] {
            let provider = crate::provider::Provider::with_id(
                id.to_string(),
                id.to_string(),
                serde_json::json!({}),
                None,
            );
            db.save_provider(app, &provider).expect("save provider");
        }
        db.set_current_provider("claude", "db-current")
            .expect("set db current");

        set_current_provider(&AppType::Claude, Some("local-valid")).expect("set local current");
        assert_eq!(
            get_effective_current_provider(&db, &AppType::Claude)
                .expect("effective current")
                .as_deref(),
            Some("local-valid"),
            "an existing local id takes priority over the DB current"
        );
        assert_eq!(
            get_current_provider(&AppType::Claude).as_deref(),
            Some("local-valid")
        );

        for stale in ["deleted", "codex-only"] {
            set_current_provider(&AppType::Claude, Some(stale)).expect("set stale local current");
            assert_eq!(
                get_effective_current_provider(&db, &AppType::Claude)
                    .expect("effective current")
                    .as_deref(),
                Some("db-current"),
                "unknown local id {stale} should fall back to the DB current"
            );
            assert_eq!(
                get_current_provider(&AppType::Claude),
                None,
                "unknown local id {stale} should be cleared"
            );
        }
    }

    fn corrupt_copies(dir: &Path) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("settings.json.corrupt-"))
            })
            .collect();
        files.sort();
        files
    }

    fn write_settings_bytes(dir: &Path, bytes: &[u8]) -> PathBuf {
        let path = dir.join("settings.json");
        fs::write(&path, bytes).expect("write settings");
        path
    }

    fn assert_single_corrupt_copy(dir: &Path, original: &[u8]) {
        let copies = corrupt_copies(dir);
        assert_eq!(copies.len(), 1, "expected one quarantine copy: {copies:?}");
        assert_eq!(fs::read(&copies[0]).expect("read copy"), original);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&copies[0])
                .expect("copy metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "quarantine copy holds secrets");
        }
    }

    fn as_json(settings: &AppSettings) -> serde_json::Value {
        serde_json::to_value(settings).expect("serialize settings")
    }

    #[test]
    fn empty_object_deserializes_to_defaults() {
        let settings: AppSettings =
            serde_json::from_str("{}").expect("every AppSettings field must have a serde default");
        assert_eq!(as_json(&settings), as_json(&AppSettings::default()));
    }

    #[test]
    fn load_from_path_round_trips_valid_file_without_quarantine() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let settings = AppSettings {
            language: Some("ja".to_string()),
            claude_config_dir: Some("/opt/claude".to_string()),
            current_provider_codex: Some("p1".to_string()),
            skill_sync_method: SyncMethod::Copy,
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "secret".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        save_settings_to_path(&path, &settings).expect("save settings");
        let loaded = AppSettings::load_from_path(&path);

        assert_eq!(as_json(&loaded), as_json(&settings));
        assert!(corrupt_copies(dir.path()).is_empty());
    }

    #[test]
    fn load_from_path_missing_file_returns_defaults_without_quarantine() {
        let dir = tempfile::tempdir().expect("tempdir");
        let loaded = AppSettings::load_from_path(&dir.path().join("settings.json"));

        assert_eq!(as_json(&loaded), as_json(&AppSettings::default()));
        assert!(corrupt_copies(dir.path()).is_empty());
    }

    #[test]
    fn load_from_path_drops_only_unknown_enum_value_and_quarantines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = serde_json::to_vec_pretty(&serde_json::json!({
            "language": "en",
            "skillSyncMethod": "bogus",
            "claudeConfigDir": "/x",
            "webdavSync": {
                "enabled": true,
                "baseUrl": "https://dav.example.com",
                "username": "alice",
                "password": "secret",
                "status": { "lastSyncAt": 200 }
            }
        }))
        .expect("serialize fixture");
        let path = write_settings_bytes(dir.path(), &original);

        let loaded = AppSettings::load_from_path(&path);

        assert_eq!(loaded.language.as_deref(), Some("en"));
        assert_eq!(loaded.claude_config_dir.as_deref(), Some("/x"));
        assert_eq!(loaded.skill_sync_method, SyncMethod::default());
        let webdav = loaded.webdav_sync.expect("webdav settings kept");
        assert!(webdav.enabled);
        assert_eq!(webdav.base_url, "https://dav.example.com");
        assert_eq!(webdav.username, "alice");
        assert_eq!(webdav.password, "secret");
        assert_eq!(webdav.status.last_sync_at, Some(200));
        assert_single_corrupt_copy(dir.path(), &original);
    }

    #[test]
    fn load_from_path_drops_only_mistyped_field() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = serde_json::to_vec(&serde_json::json!({
            "language": 42,
            "showInTray": false,
            "currentProviderClaude": "p1",
            "skillStorageLocation": "unified"
        }))
        .expect("serialize fixture");
        let path = write_settings_bytes(dir.path(), &original);

        let loaded = AppSettings::load_from_path(&path);

        assert_eq!(loaded.language, None);
        assert!(!loaded.show_in_tray);
        assert_eq!(loaded.current_provider_claude.as_deref(), Some("p1"));
        assert_eq!(loaded.skill_storage_location, SkillStorageLocation::Unified);
        assert_single_corrupt_copy(dir.path(), &original);
    }

    #[test]
    fn load_from_path_invalid_json_returns_defaults_and_quarantines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = b"\xff\xfe{\"language\": \"en\", truncated".to_vec();
        let path = write_settings_bytes(dir.path(), &original);

        let loaded = AppSettings::load_from_path(&path);

        assert_eq!(as_json(&loaded), as_json(&AppSettings::default()));
        assert_single_corrupt_copy(dir.path(), &original);
    }

    #[test]
    fn load_from_path_non_object_root_returns_defaults_and_quarantines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = b"[1,2]".to_vec();
        let path = write_settings_bytes(dir.path(), &original);

        let loaded = AppSettings::load_from_path(&path);

        assert_eq!(as_json(&loaded), as_json(&AppSettings::default()));
        assert_single_corrupt_copy(dir.path(), &original);
    }

    #[test]
    fn quarantine_never_overwrites_an_existing_copy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");

        quarantine_settings_file(&path, b"first");
        quarantine_settings_file(&path, b"second");

        let copies = corrupt_copies(dir.path());
        assert_eq!(copies.len(), 2, "{copies:?}");
        let mut contents: Vec<Vec<u8>> = copies
            .iter()
            .map(|copy| fs::read(copy).expect("read copy"))
            .collect();
        contents.sort();
        assert_eq!(contents, vec![b"first".to_vec(), b"second".to_vec()]);
    }

    /// 损坏文件被改写前每次启动都会重新加载，同一内容只保留一份副本。
    #[test]
    fn repeated_loads_of_same_corrupt_file_keep_a_single_copy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = br#"{"language":"en","skillSyncMethod":"bogus"}"#.to_vec();
        let path = write_settings_bytes(dir.path(), &original);

        for _ in 0..3 {
            let loaded = AppSettings::load_from_path(&path);
            assert_eq!(loaded.language.as_deref(), Some("en"));
        }

        assert_single_corrupt_copy(dir.path(), &original);

        let changed = br#"{"language":"ja","skillSyncMethod":"bogus"}"#.to_vec();
        fs::write(&path, &changed).expect("rewrite settings");
        AppSettings::load_from_path(&path);

        let mut contents: Vec<Vec<u8>> = corrupt_copies(dir.path())
            .iter()
            .map(|copy| fs::read(copy).expect("read copy"))
            .collect();
        contents.sort();
        let mut expected = vec![original, changed];
        expected.sort();
        assert_eq!(contents, expected);
    }

    #[cfg(unix)]
    #[test]
    fn save_settings_to_path_tightens_existing_world_readable_file() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = write_settings_bytes(dir.path(), b"{}");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod 0644");

        save_settings_to_path(&path, &AppSettings::default()).expect("save settings");

        let mode = fs::metadata(&path).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    /// 后台写入（如切换供应商）必须等到 update_settings_with 的读-改-写完成后再执行，
    /// 双方的修改都要保留。
    #[test]
    #[serial_test::serial]
    fn update_settings_with_does_not_lose_concurrent_writes() {
        struct RestoreTestHome(Option<std::ffi::OsString>);
        impl Drop for RestoreTestHome {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }

        let home = tempfile::tempdir().expect("tempdir");
        let _restore = RestoreTestHome(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        update_settings(AppSettings::default()).expect("reset settings");

        let (lock_held_tx, lock_held_rx) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            update_settings_with(|current| {
                lock_held_tx.send(()).expect("signal lock held");
                std::thread::sleep(std::time::Duration::from_millis(50));
                AppSettings {
                    language: Some("en".to_string()),
                    ..current.clone()
                }
            })
            .expect("update settings")
        });

        lock_held_rx.recv().expect("writer started");
        set_current_provider(&AppType::Claude, Some("p2")).expect("set current provider");
        let (previous, saved) = writer.join().expect("writer thread");

        assert_eq!(previous.language, None);
        assert_eq!(saved.language.as_deref(), Some("en"));
        assert_eq!(saved.current_provider_claude, None);

        let settings = get_settings();
        assert_eq!(settings.language.as_deref(), Some("en"));
        assert_eq!(settings.current_provider_claude.as_deref(), Some("p2"));

        let on_disk =
            AppSettings::load_from_path(&home.path().join(".cc-switch").join("settings.json"));
        assert_eq!(on_disk.language.as_deref(), Some("en"));
        assert_eq!(on_disk.current_provider_claude.as_deref(), Some("p2"));

        update_settings(AppSettings::default()).expect("reset settings");
    }

    #[test]
    fn usage_log_retain_days_defaults_and_clamps() {
        assert_eq!(clamp_usage_log_retain_days(None), 30);
        assert_eq!(clamp_usage_log_retain_days(Some(0)), 30);
        assert_eq!(clamp_usage_log_retain_days(Some(7)), 30);
        assert_eq!(clamp_usage_log_retain_days(Some(30)), 30);
        assert_eq!(clamp_usage_log_retain_days(Some(90)), 90);
        assert_eq!(clamp_usage_log_retain_days(Some(365)), 365);
        assert_eq!(clamp_usage_log_retain_days(Some(1000)), 365);
        assert_eq!(clamp_usage_log_retain_days(Some(u32::MAX)), 365);
    }

    #[test]
    fn usage_log_retain_days_round_trips_as_camel_case() {
        let defaults = serde_json::to_value(AppSettings::default()).expect("serialize defaults");
        assert!(
            defaults.get("usageLogRetainDays").is_none(),
            "an unset retention must not be written out"
        );

        let settings = AppSettings {
            usage_log_retain_days: Some(90),
            ..AppSettings::default()
        };
        let json = serde_json::to_value(&settings).expect("serialize settings");
        assert_eq!(json["usageLogRetainDays"], serde_json::json!(90));

        let parsed: AppSettings = serde_json::from_value(json).expect("deserialize settings");
        assert_eq!(parsed.usage_log_retain_days, Some(90));

        let legacy: AppSettings =
            serde_json::from_value(serde_json::json!({})).expect("deserialize legacy settings");
        assert_eq!(legacy.usage_log_retain_days, None);
    }

    #[test]
    fn lightweight_on_close_defaults_false_when_missing() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({
            "showInTray": true,
            "minimizeToTrayOnClose": true,
            "silentStartup": true
        }))
        .expect("legacy settings");

        assert!(!settings.lightweight_on_close);
        assert!(!AppSettings::default().lightweight_on_close);
    }

    #[test]
    fn lightweight_on_close_round_trips() {
        let settings = AppSettings {
            lightweight_on_close: true,
            ..AppSettings::default()
        };

        let value = serde_json::to_value(&settings).expect("serialize settings");
        assert_eq!(value["lightweightOnClose"], serde_json::json!(true));

        let restored: AppSettings = serde_json::from_value(value).expect("deserialize settings");
        assert!(restored.lightweight_on_close);
    }
}

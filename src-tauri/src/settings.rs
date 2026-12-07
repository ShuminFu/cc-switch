use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::app_config::AppType;
use crate::config::{atomic_write_with_options, AtomicWriteOptions, FileMode};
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
    /// sha256 of the skills.zip this device last uploaded (or found unchanged).
    /// Together with `last_skills_zip_etag` it lets an auto upload skip an
    /// unchanged skills.zip; a download clears both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_skills_zip_sha256: Option<String>,
    /// Remote ETag of that skills.zip, read back after this device's own PUT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_skills_zip_etag: Option<String>,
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
        // Values that end up in request headers or the object key must not carry
        // control characters (a hand-edited settings.json could otherwise make
        // request signing fail on every sync).
        for (zh_label, en_label, value) in [
            ("存储桶 (Bucket)", "Bucket", &self.bucket),
            ("区域 (Region)", "Region", &self.region),
            ("Access Key ID", "Access Key ID", &self.access_key_id),
            ("Endpoint", "Endpoint", &self.endpoint),
            ("远程根目录", "Remote Root Directory", &self.remote_root),
            ("同步配置名", "Sync Profile Name", &self.profile),
        ] {
            if value.chars().any(char::is_control) {
                return Err(crate::error::AppError::localized(
                    "s3.field.control_chars",
                    format!("S3 配置项「{zh_label}」包含控制字符"),
                    format!("S3 setting \"{en_label}\" contains control characters."),
                ));
            }
        }
        // `.`/`..` segments are resolved by URL parsing and could retarget the
        // object key (or, on path-style endpoints, another bucket). Empty
        // segments (`a//b`) are accepted by S3 and stay allowed.
        for (zh_label, en_label, value) in [
            ("远程根目录", "Remote Root Directory", &self.remote_root),
            ("同步配置名", "Sync Profile Name", &self.profile),
        ] {
            if value
                .split('/')
                .any(|segment| segment == "." || segment == "..")
            {
                return Err(crate::error::AppError::localized(
                    "s3.path.dot_segment",
                    format!("S3 配置项「{zh_label}」不能包含 \".\" 或 \"..\" 路径段"),
                    format!(
                        "S3 setting \"{en_label}\" must not contain \".\" or \"..\" path segments."
                    ),
                ));
            }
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
            preferred_terminal: None,
            local_migrations: None,
        }
    }
}

impl AppSettings {
    /// The device-level current provider id stored for `app_type`.
    pub fn current_provider_for(&self, app_type: &AppType) -> Option<&String> {
        match app_type {
            AppType::Claude => self.current_provider_claude.as_ref(),
            AppType::ClaudeDesktop => self.current_provider_claude_desktop.as_ref(),
            AppType::Codex => self.current_provider_codex.as_ref(),
            AppType::Gemini => self.current_provider_gemini.as_ref(),
            AppType::GrokBuild => self.current_provider_grokbuild.as_ref(),
            AppType::OpenCode => self.current_provider_opencode.as_ref(),
            AppType::OpenClaw => self.current_provider_openclaw.as_ref(),
            AppType::Hermes => self.current_provider_hermes.as_ref(),
        }
    }

    /// Set (or clear) the device-level current provider id for `app_type`.
    pub fn set_current_provider_for(&mut self, app_type: &AppType, id: Option<String>) {
        let slot = match app_type {
            AppType::Claude => &mut self.current_provider_claude,
            AppType::ClaudeDesktop => &mut self.current_provider_claude_desktop,
            AppType::Codex => &mut self.current_provider_codex,
            AppType::Gemini => &mut self.current_provider_gemini,
            AppType::GrokBuild => &mut self.current_provider_grokbuild,
            AppType::OpenCode => &mut self.current_provider_opencode,
            AppType::OpenClaw => &mut self.current_provider_openclaw,
            AppType::Hermes => &mut self.current_provider_hermes,
        };
        *slot = id;
    }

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

    /// Load settings from `path`, tolerating damaged content.
    ///
    /// - missing/unreadable file → defaults;
    /// - empty or whitespace-only file → defaults, no backup;
    /// - top-level keys that fail to parse are dropped (the rest is kept) and
    ///   the original file is preserved as `<name>.invalid-<ts>`;
    /// - syntax errors / non-object roots → `<name>.corrupt-<ts>` + defaults.
    ///
    /// Dropped values are never logged: they may hold credentials.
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

        let content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(err) => {
                let backup = backup_unparseable_settings_file(path, err.as_bytes(), "corrupt");
                log::error!(
                    "设置文件不是有效的 UTF-8，将使用默认设置。路径: {}, 备份: {}",
                    path.display(),
                    describe_backup(&backup)
                );
                return Self::default();
            }
        };

        if content.trim().is_empty() {
            log::warn!("设置文件为空，将使用默认设置。路径: {}", path.display());
            return Self::default();
        }

        match parse_settings_lenient(&content) {
            Ok((mut settings, dropped)) => {
                if !dropped.is_empty() {
                    let backup =
                        backup_unparseable_settings_file(path, content.as_bytes(), "invalid");
                    log::warn!(
                        "设置文件中以下字段无法解析，已忽略并保留其余设置: {:?}。路径: {}, 原文件备份: {}",
                        dropped,
                        path.display(),
                        describe_backup(&backup)
                    );
                }
                settings.normalize_paths();
                settings
            }
            Err(err) => {
                let backup = backup_unparseable_settings_file(path, content.as_bytes(), "corrupt");
                // Only the error category and position: serde messages may quote values.
                log::error!(
                    "解析设置文件失败，将使用默认设置。路径: {}, 错误: {:?} (line {}, column {}), 原文件备份: {}",
                    path.display(),
                    err.classify(),
                    err.line(),
                    err.column(),
                    describe_backup(&backup)
                );
                Self::default()
            }
        }
    }
}

/// Parse settings, dropping only the top-level keys that fail to deserialize.
///
/// Returns the settings and the names of the dropped keys. Fails on a JSON
/// syntax error or when the root is not an object. Every `AppSettings` field
/// has a serde default, so each key can be checked on its own (O(k)).
fn parse_settings_lenient(content: &str) -> Result<(AppSettings, Vec<String>), serde_json::Error> {
    let strict_err = match serde_json::from_str::<AppSettings>(content) {
        Ok(settings) => return Ok((settings, Vec::new())),
        Err(err) => err,
    };

    let value: serde_json::Value = serde_json::from_str(content)?;
    let serde_json::Value::Object(map) = value else {
        return Err(strict_err);
    };

    let mut kept = serde_json::Map::new();
    let mut dropped = Vec::new();
    for (key, value) in map {
        let mut single = serde_json::Map::new();
        single.insert(key.clone(), value);
        if serde_json::from_value::<AppSettings>(serde_json::Value::Object(single.clone())).is_ok()
        {
            kept.extend(single);
        } else {
            dropped.push(key);
        }
    }

    let settings = serde_json::from_value::<AppSettings>(serde_json::Value::Object(kept))?;
    Ok((settings, dropped))
}

fn describe_backup(backup: &Option<PathBuf>) -> String {
    backup
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "<备份失败>".to_string())
}

/// Preserve the bytes of a settings file that could not be fully parsed as
/// `<name>.<kind>-<YYYYmmdd_HHMMSS>` next to it (mode 0600, never overwriting
/// an existing file). When an earlier `<name>.{invalid,corrupt}-*` backup has
/// identical bytes, no new copy is made and that backup is returned.
fn backup_unparseable_settings_file(path: &Path, bytes: &[u8], kind: &str) -> Option<PathBuf> {
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };

    if let Some(existing) = find_identical_settings_backup(&dir, &file_name, bytes) {
        return Some(existing);
    }

    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    for attempt in 0..100u32 {
        let candidate = if attempt == 0 {
            dir.join(format!("{file_name}.{kind}-{ts}"))
        } else {
            dir.join(format!("{file_name}.{kind}-{ts}-{attempt}"))
        };
        match create_owner_only_file(&candidate) {
            Ok(mut file) => {
                use std::io::Write;
                if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    log::warn!("写入设置备份失败 {}: {err}", candidate.display());
                    drop(file);
                    let _ = fs::remove_file(&candidate);
                    return None;
                }
                return Some(candidate);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                log::warn!("创建设置备份失败 {}: {err}", candidate.display());
                return None;
            }
        }
    }
    log::warn!(
        "创建设置备份失败: {} 的备份文件名均已被占用",
        path.display()
    );
    None
}

fn find_identical_settings_backup(dir: &Path, file_name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let prefixes = [
        format!("{file_name}.invalid-"),
        format!("{file_name}.corrupt-"),
    ];
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            prefixes
                .iter()
                .any(|prefix| name.starts_with(prefix.as_str()))
        })
        .filter(|entry| {
            entry
                .metadata()
                .map(|meta| meta.is_file() && meta.len() == bytes.len() as u64)
                .unwrap_or(false)
        })
        .map(|entry| entry.path())
        .find(|candidate| fs::read(candidate).is_ok_and(|existing| existing == bytes))
}

/// Create a new file (failing if it exists) readable only by the owner.
fn create_owner_only_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // The umask can only narrow the mode; make it exactly 0600.
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

fn save_settings_file(settings: &AppSettings) -> Result<(), AppError> {
    let Some(path) = AppSettings::settings_path() else {
        return Err(AppError::Config("无法获取用户主目录".to_string()));
    };
    save_settings_to_path(&path, settings)
}

/// Atomically write `settings` (normalized) to `path` with mode 0600.
fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), AppError> {
    let mut normalized = settings.clone();
    normalized.normalize_paths();

    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write_with_options(
        path,
        json.as_bytes(),
        AtomicWriteOptions {
            mode: FileMode::Force(0o600),
            durable: true,
        },
    )
}

static SETTINGS_STORE: OnceLock<RwLock<AppSettings>> = OnceLock::new();

fn settings_store() -> &'static RwLock<AppSettings> {
    SETTINGS_STORE.get_or_init(|| RwLock::new(AppSettings::load_from_file()))
}

/// Read access to the settings store, recovering from a poisoned lock.
///
/// A poisoned lock must not turn into "no settings": that would silently send
/// every `*_config_dir` override back to the default directory.
fn read_store() -> RwLockReadGuard<'static, AppSettings> {
    settings_store().read().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    })
}

fn write_store_of(store: &RwLock<AppSettings>) -> RwLockWriteGuard<'_, AppSettings> {
    store.write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    })
}

/// Compute, persist and publish the next settings under one write lock.
///
/// `f` sees the state under the lock; the result is normalized, saved with
/// `save` and only then stored in memory, so file and memory never diverge
/// and concurrent writers cannot interleave. Returns `(previous, saved)`.
fn update_store_with<F, S>(
    store: &RwLock<AppSettings>,
    save: S,
    f: F,
) -> Result<(AppSettings, AppSettings), AppError>
where
    F: FnOnce(&AppSettings) -> AppSettings,
    S: FnOnce(&AppSettings) -> Result<(), AppError>,
{
    let mut guard = write_store_of(store);
    let mut next = f(&guard);
    next.normalize_paths();
    save(&next)?;
    let previous = std::mem::replace(&mut *guard, next.clone());
    Ok((previous, next))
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

/// Replace the settings. The write lock is held across the file write and
/// the memory update.
pub fn update_settings(new_settings: AppSettings) -> Result<(), AppError> {
    update_store_with(settings_store(), save_settings_file, |_| new_settings).map(|_| ())
}

/// Compute the next settings from the current ones under the write lock,
/// persist them and update memory. Returns `(previous, saved)`.
///
/// Use this instead of `get_settings()` + `update_settings()` whenever the
/// new value depends on the current one (no TOCTOU window).
pub fn update_settings_with<F>(f: F) -> Result<(AppSettings, AppSettings), AppError>
where
    F: FnOnce(&AppSettings) -> AppSettings,
{
    update_store_with(settings_store(), save_settings_file, f)
}

fn mutate_settings<F>(mutator: F) -> Result<(), AppError>
where
    F: FnOnce(&mut AppSettings),
{
    update_settings_with(|current| {
        let mut next = current.clone();
        mutator(&mut next);
        next
    })
    .map(|_| ())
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
    *write_store_of(settings_store()) = fresh_settings;
    Ok(())
}

pub fn get_claude_override_dir() -> Option<PathBuf> {
    let settings = read_store();
    settings
        .claude_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_codex_override_dir() -> Option<PathBuf> {
    let settings = read_store();
    settings
        .codex_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_gemini_override_dir() -> Option<PathBuf> {
    let settings = read_store();
    settings
        .gemini_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_grok_override_dir() -> Option<PathBuf> {
    let settings = read_store();
    settings
        .grok_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_opencode_override_dir() -> Option<PathBuf> {
    let settings = read_store();
    settings
        .opencode_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_openclaw_override_dir() -> Option<PathBuf> {
    let settings = read_store();
    settings
        .openclaw_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_hermes_override_dir() -> Option<PathBuf> {
    let settings = read_store();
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
    read_store().current_provider_for(app_type).cloned()
}

/// 设置指定应用类型的当前供应商 ID（保存到本地 settings）
///
/// 这是设备级别的设置，不随数据库同步。
/// 传入 `None` 会清除当前供应商设置。
pub fn set_current_provider(app_type: &AppType, id: Option<&str>) -> Result<(), AppError> {
    let id_owned = id.map(|s| s.to_string());
    mutate_settings(|settings| settings.set_current_provider_for(app_type, id_owned))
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
    resolve_effective_current_provider(db, app_type, get_current_provider(app_type), || {
        let _ = set_current_provider(app_type, None);
    })
}

/// Validate `local_id` against the database (a cheap `EXISTS` query, no JSON
/// parsing), clearing it through `clear_local` when it is stale, and fall back
/// to the database `is_current` flag.
pub(crate) fn resolve_effective_current_provider(
    db: &crate::database::Database,
    app_type: &AppType,
    local_id: Option<String>,
    clear_local: impl FnOnce(),
) -> Result<Option<String>, AppError> {
    if let Some(local_id) = local_id {
        // 2. 验证该 ID 在数据库中存在
        if db.provider_exists(&local_id, app_type.as_str())? {
            // 存在，直接返回
            return Ok(Some(local_id));
        }

        // 3. 不存在，清理本地 settings
        log::warn!(
            "本地 settings 中的供应商 {} ({}) 在数据库中不存在，将清理并 fallback 到数据库",
            local_id,
            app_type.as_str()
        );
        clear_local();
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
    read_store().webdav_sync.clone()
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

// ===== S3 同步设置管理函数 =====

pub fn get_s3_sync_settings() -> Option<S3SyncSettings> {
    read_store().s3_sync.clone()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;

    fn valid_s3_settings() -> S3SyncSettings {
        S3SyncSettings {
            region: "us-east-1".to_string(),
            bucket: "my-bucket".to_string(),
            access_key_id: "AKID".to_string(),
            secret_access_key: "SECRET".to_string(),
            ..S3SyncSettings::default()
        }
    }

    #[test]
    fn s3_validate_rejects_dot_segments_and_control_chars() {
        assert!(valid_s3_settings().validate().is_ok());

        let rejected = [
            S3SyncSettings {
                profile: "..".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                profile: "work/.".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                remote_root: "x/../y".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                remote_root: "../other-bucket".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                access_key_id: "AK\u{1}".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                bucket: "bucket\n".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                region: "us-east-1\t".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                endpoint: "http://minio\u{7f}:9000".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                remote_root: "root\r".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                profile: "a\u{0}b".to_string(),
                ..valid_s3_settings()
            },
        ];
        for settings in rejected {
            let err = settings
                .validate()
                .expect_err("invalid S3 settings must be rejected");
            assert!(
                !err.to_string().contains("AK\u{1}"),
                "error must not echo the value: {err}"
            );
        }
    }

    #[test]
    fn s3_validate_allows_empty_segments() {
        for settings in [
            S3SyncSettings {
                remote_root: "a//b".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                profile: "工作 1".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                profile: "a+b#c".to_string(),
                ..valid_s3_settings()
            },
            S3SyncSettings {
                profile: "v1.2..x".to_string(),
                remote_root: ".hidden/root".to_string(),
                ..valid_s3_settings()
            },
        ] {
            assert!(
                settings.validate().is_ok(),
                "should be accepted: root={:?} profile={:?}",
                settings.remote_root,
                settings.profile
            );
        }
    }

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

    fn backups_in(dir: &Path, kind: &str) -> Vec<PathBuf> {
        let prefix = format!("settings.json.{kind}-");
        let mut found: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .map(|entry| entry.path())
            .collect();
        found.sort();
        found
    }

    fn temp_files_in(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".tmp") || name.contains(".tmp."))
            .collect()
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn lenient_parse_drops_only_invalid_field() {
        let content = serde_json::json!({
            "skillSyncMethod": "hardlink",
            "currentProviderClaude": "a",
            "showInTray": false
        })
        .to_string();

        let (settings, dropped) = parse_settings_lenient(&content).expect("lenient parse");

        assert_eq!(settings.current_provider_claude.as_deref(), Some("a"));
        assert!(!settings.show_in_tray);
        assert_eq!(settings.skill_sync_method, SyncMethod::default());
        assert_eq!(dropped, vec!["skillSyncMethod".to_string()]);
    }

    #[test]
    fn lenient_parse_keeps_everything_when_valid() {
        let content = r#"{"currentProviderCodex":"x","language":"ja"}"#;
        let (settings, dropped) = parse_settings_lenient(content).expect("parse");
        assert_eq!(settings.current_provider_codex.as_deref(), Some("x"));
        assert!(dropped.is_empty());
    }

    #[test]
    fn lenient_parse_rejects_syntax_error() {
        assert!(parse_settings_lenient(r#"{"currentProviderClaude": "a",,}"#).is_err());
        assert!(parse_settings_lenient(r#"{"currentProviderClaude": "a""#).is_err());
        // A non-object root is rejected as well.
        assert!(parse_settings_lenient("[1, 2]").is_err());
        assert!(parse_settings_lenient("\"text\"").is_err());
    }

    #[test]
    fn load_backs_up_file_with_dropped_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let content = serde_json::to_string_pretty(&serde_json::json!({
            "skillStorageLocation": "somewhere_new",
            "currentProviderClaude": "a",
            "currentProviderCodex": "b",
            "webdavSync": {
                "enabled": true,
                "baseUrl": "https://dav.example.com",
                "username": "user",
                "password": "secret"
            }
        }))
        .unwrap();
        fs::write(&path, &content).unwrap();

        let settings = AppSettings::load_from_path(&path);

        assert_eq!(settings.current_provider_claude.as_deref(), Some("a"));
        assert_eq!(settings.current_provider_codex.as_deref(), Some("b"));
        let webdav = settings.webdav_sync.expect("webdav settings kept");
        assert_eq!(webdav.base_url, "https://dav.example.com");
        assert_eq!(webdav.password, "secret");
        assert_eq!(
            settings.skill_storage_location,
            SkillStorageLocation::default()
        );

        let backups = backups_in(dir.path(), "invalid");
        assert_eq!(backups.len(), 1, "exactly one backup: {backups:?}");
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), content);
        assert!(backups_in(dir.path(), "corrupt").is_empty());
        #[cfg(unix)]
        assert_eq!(mode_of(&backups[0]), 0o600);
        // The original file itself is left untouched by loading.
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
    }

    #[test]
    fn load_backs_up_corrupt_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let content = r#"{"currentProviderClaude": "a", "webdavSync": {"password": "#;
        fs::write(&path, content).unwrap();

        let first = AppSettings::load_from_path(&path);
        let second = AppSettings::load_from_path(&path);

        assert!(first.current_provider_claude.is_none());
        assert!(second.current_provider_claude.is_none());
        let backups = backups_in(dir.path(), "corrupt");
        assert_eq!(backups.len(), 1, "only one backup: {backups:?}");
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), content);
        #[cfg(unix)]
        assert_eq!(mode_of(&backups[0]), 0o600);

        // A different broken content gets its own backup, never overwriting the first.
        fs::write(&path, "{ broken").unwrap();
        AppSettings::load_from_path(&path);
        let backups = backups_in(dir.path(), "corrupt");
        assert_eq!(backups.len(), 2, "{backups:?}");
        assert!(backups
            .iter()
            .any(|p| fs::read_to_string(p).unwrap() == content));
    }

    #[test]
    fn load_empty_file_makes_no_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        for content in ["", "  \n\t"] {
            fs::write(&path, content).unwrap();
            let settings = AppSettings::load_from_path(&path);
            assert!(settings.show_in_tray, "defaults expected");
        }

        assert!(backups_in(dir.path(), "corrupt").is_empty());
        assert!(backups_in(dir.path(), "invalid").is_empty());
    }

    #[test]
    fn load_missing_file_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings::load_from_path(&dir.path().join("settings.json"));
        assert!(settings.show_in_tray);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn load_normalizes_paths_on_lenient_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"skillSyncMethod": "hardlink", "codexConfigDir": "  /tmp/codex  ", "language": "xx"}"#,
        )
        .unwrap();

        let settings = AppSettings::load_from_path(&path);

        assert_eq!(settings.codex_config_dir.as_deref(), Some("/tmp/codex"));
        assert!(settings.language.is_none());
    }

    #[test]
    fn update_settings_with_passes_locked_state_to_closure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = RwLock::new(AppSettings {
            current_provider_claude: Some("b".to_string()),
            ..AppSettings::default()
        });

        let (previous, saved) = update_store_with(
            &store,
            |next| save_settings_to_path(&path, next),
            |current| {
                // The write lock is held while the closure runs.
                assert!(store.try_read().is_err(), "closure must run under the lock");
                assert_eq!(current.current_provider_claude.as_deref(), Some("b"));
                AppSettings {
                    current_provider_claude: current.current_provider_claude.clone(),
                    codex_config_dir: Some("  /tmp/codex  ".to_string()),
                    ..AppSettings::default()
                }
            },
        )
        .unwrap();

        assert_eq!(previous.current_provider_claude.as_deref(), Some("b"));
        assert!(previous.codex_config_dir.is_none());
        // Saved value is normalized, persisted and published.
        assert_eq!(saved.codex_config_dir.as_deref(), Some("/tmp/codex"));
        let in_memory = store.read().unwrap().clone();
        assert_eq!(in_memory.codex_config_dir.as_deref(), Some("/tmp/codex"));
        assert_eq!(in_memory.current_provider_claude.as_deref(), Some("b"));
        let on_disk = AppSettings::load_from_path(&path);
        assert_eq!(on_disk.codex_config_dir.as_deref(), Some("/tmp/codex"));
        assert_eq!(on_disk.current_provider_claude.as_deref(), Some("b"));
    }

    #[test]
    fn update_settings_with_keeps_memory_when_save_fails() {
        let store = RwLock::new(AppSettings {
            current_provider_codex: Some("a".to_string()),
            ..AppSettings::default()
        });

        let result = update_store_with(
            &store,
            |_| Err(AppError::Message("disk full".to_string())),
            |_| AppSettings {
                current_provider_codex: Some("b".to_string()),
                ..AppSettings::default()
            },
        );

        assert!(result.is_err());
        assert_eq!(
            store.read().unwrap().current_provider_codex.as_deref(),
            Some("a")
        );
    }

    #[test]
    fn current_provider_accessors_cover_every_app() {
        let mut settings = AppSettings::default();
        for (index, app) in AppType::all().enumerate() {
            settings.set_current_provider_for(&app, Some(format!("id-{index}")));
        }
        for (index, app) in AppType::all().enumerate() {
            assert_eq!(
                settings.current_provider_for(&app).cloned(),
                Some(format!("id-{index}"))
            );
        }
        assert_eq!(settings.current_provider_claude.as_deref(), Some("id-0"));
        assert_eq!(settings.current_provider_hermes.as_deref(), Some("id-7"));
    }

    fn provider_db(
        app_type: &AppType,
        ids: &[&str],
        current: Option<&str>,
    ) -> crate::database::Database {
        let db = crate::database::Database::memory().expect("memory db");
        for id in ids {
            let provider = crate::provider::Provider::with_id(
                id.to_string(),
                id.to_string(),
                serde_json::json!({}),
                None,
            );
            db.save_provider(app_type.as_str(), &provider)
                .expect("save provider");
        }
        if let Some(current) = current {
            db.set_current_provider(app_type.as_str(), current)
                .expect("set current");
        }
        db
    }

    #[test]
    fn effective_current_provider_prefers_valid_local_id() {
        let app = AppType::Codex;
        let db = provider_db(&app, &["local", "db-current"], Some("db-current"));
        let mut cleared = false;

        let effective =
            resolve_effective_current_provider(&db, &app, Some("local".to_string()), || {
                cleared = true;
            })
            .expect("resolve");

        assert_eq!(effective.as_deref(), Some("local"));
        assert!(!cleared, "a valid local id must not be cleared");
    }

    #[test]
    fn effective_current_provider_clears_stale_local_id_and_falls_back_to_db() {
        let app = AppType::Claude;
        let db = provider_db(&app, &["db-current"], Some("db-current"));
        // The same id under another app does not make the local id valid.
        let other = crate::provider::Provider::with_id(
            "stale".to_string(),
            "stale".to_string(),
            serde_json::json!({}),
            None,
        );
        db.save_provider(AppType::Codex.as_str(), &other)
            .expect("save other app provider");
        let mut cleared = false;

        let effective =
            resolve_effective_current_provider(&db, &app, Some("stale".to_string()), || {
                cleared = true;
            })
            .expect("resolve");

        assert_eq!(effective.as_deref(), Some("db-current"));
        assert!(cleared, "a stale local id must be cleared");
    }

    #[test]
    fn effective_current_provider_without_local_id_uses_db() {
        let app = AppType::Gemini;
        let db = provider_db(&app, &["a", "b"], Some("b"));
        let mut cleared = false;

        let effective = resolve_effective_current_provider(&db, &app, None, || cleared = true)
            .expect("resolve");
        assert_eq!(effective.as_deref(), Some("b"));
        assert!(!cleared);

        let empty = provider_db(&app, &[], None);
        let effective =
            resolve_effective_current_provider(&empty, &app, None, || {}).expect("resolve empty");
        assert!(effective.is_none());
    }

    #[test]
    fn save_settings_is_atomic_and_0600() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = AppSettings {
            current_provider_claude: Some("a".to_string()),
            ..AppSettings::default()
        };

        // New file.
        save_settings_to_path(&path, &settings).unwrap();
        let loaded = AppSettings::load_from_path(&path);
        assert_eq!(loaded.current_provider_claude.as_deref(), Some("a"));
        assert!(temp_files_in(dir.path()).is_empty());
        #[cfg(unix)]
        assert_eq!(mode_of(&path), 0o600);

        // Pre-existing, more permissive file.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        }
        let updated = AppSettings {
            current_provider_claude: Some("b".to_string()),
            ..AppSettings::default()
        };
        save_settings_to_path(&path, &updated).unwrap();
        let loaded = AppSettings::load_from_path(&path);
        assert_eq!(loaded.current_provider_claude.as_deref(), Some("b"));
        assert!(temp_files_in(dir.path()).is_empty());
        #[cfg(unix)]
        assert_eq!(mode_of(&path), 0o600);
    }
}

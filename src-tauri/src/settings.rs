use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::secrets::sync_credentials::CredentialStore;
use crate::services::skill::{SkillStorageLocation, SyncMethod};

/// 自定义端点配置（历史兼容，实际存储在 provider.meta.custom_endpoints）
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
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
    #[serde(default = "default_true")]
    pub pi: bool,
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
            pi: true,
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
            AppType::Pi => self.pi,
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
    /// `sequence` of the last snapshot synced (CCS-036 anti-rollback).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_remote_sequence: Option<u64>,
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
    /// In memory this always holds the real password. On disk it is blank
    /// when the password lives in the OS keychain (see `password_in_keychain`).
    #[serde(default)]
    pub password: String,
    /// Set in `settings.json` when the password is stored in the OS keychain
    /// (CMD-04). Managed by `crate::secrets::sync_credentials`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub password_in_keychain: bool,
    #[serde(default = "default_remote_root")]
    pub remote_root: String,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default)]
    pub status: WebDavSyncStatus,
    /// Keys this build does not know (written by a newer build, upstream or
    /// another fork). Kept so a load/save round trip never drops them (CCS-013).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Default for WebDavSyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_sync: false,
            base_url: String::new(),
            username: String::new(),
            password: String::new(),
            password_in_keychain: false,
            remote_root: default_remote_root(),
            profile: default_profile(),
            status: WebDavSyncStatus::default(),
            extra: serde_json::Map::new(),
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
    /// In memory this always holds the real secret. On disk it is blank when
    /// the secret lives in the OS keychain (see `secret_in_keychain`).
    #[serde(default)]
    pub secret_access_key: String,
    /// Set in `settings.json` when the secret access key is stored in the OS
    /// keychain (CMD-04). Managed by `crate::secrets::sync_credentials`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub secret_in_keychain: bool,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default = "default_remote_root")]
    pub remote_root: String,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default)]
    pub status: WebDavSyncStatus,
    /// Keys this build does not know (written by a newer build, upstream or
    /// another fork). Kept so a load/save round trip never drops them (CCS-013).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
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
            secret_in_keychain: false,
            endpoint: String::new(),
            remote_root: default_remote_root(),
            profile: default_profile(),
            status: WebDavSyncStatus::default(),
            extra: serde_json::Map::new(),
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
        // CCS-083: the remote root and profile become part of every object
        // key. '.'/'..' segments, control characters and backslashes are
        // rejected for every transport; '#', '?' and '%' are rejected here
        // because they used to cut the S3 key short (all artifacts landed on
        // one object) or turn into escapes.
        crate::services::sync_protocol::validate_remote_layout(&self.remote_root, &self.profile)?;
        for (field, value) in [
            ("remote_root", &self.remote_root),
            ("profile", &self.profile),
        ] {
            if value.contains(['#', '?', '%']) {
                return Err(crate::error::AppError::localized(
                    "s3.remote_path.invalid_char",
                    format!("S3 同步路径 {field} 不能包含 #、? 或 %: {value}"),
                    format!("The S3 sync {field} must not contain '#', '?' or '%': \"{value}\""),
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

/// End-to-end encryption of sync artifacts (SEC-06 / SVC-04).
///
/// Applies to both WebDAV and S3 sync. Managed only by the dedicated
/// `sync_encryption_*` commands, never by `save_settings`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncEncryptionSettings {
    /// When true, uploads are encrypted and refused if the passphrase is
    /// unavailable (never silently uploaded in plaintext).
    #[serde(default)]
    pub enabled: bool,
    /// In memory the real passphrase; blank on disk when it is stored in the
    /// OS keychain (see `passphrase_in_keychain`).
    #[serde(default)]
    pub passphrase: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub passphrase_in_keychain: bool,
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
    /// 会话用量自动扫描开关（默认开启=自动模式）。关闭后停止后台定时扫描
    /// 各客户端会话日志，仅在用户点击"立即同步"时手动扫描；只管扫描时机，
    /// 代理接管记账与启动费用回填（不读会话文件）不受此开关影响。
    #[serde(default = "default_session_auto_sync_enabled")]
    pub session_auto_sync_enabled: bool,
    /// Whether to show the failover toggle independently on the main page
    #[serde(default)]
    pub enable_failover_toggle: bool,
    /// Whether to show the project profile switcher on the main page header
    #[serde(default = "default_show_profile_switcher")]
    pub show_profile_switcher: bool,
    /// Keep Codex ChatGPT login material in auth.json when switching to third-party providers.
    /// Opt-in: defaults to false (integration decision 2, CCS-007), so a
    /// third-party switch removes auth.json; a ChatGPT login is backed up first.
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
    /// User has confirmed the WebDAV auto-sync traffic warning
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sync_confirmed: Option<bool>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pi_config_dir: Option<String>,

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
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub skill_sync_method: SyncMethod,
    /// Skill 存储位置：cc_switch（默认）或 unified（~/.agents/skills/）
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub skill_storage_location: SkillStorageLocation,

    // ===== WebDAV 同步设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webdav_sync: Option<WebDavSyncSettings>,

    // ===== S3 同步设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s3_sync: Option<S3SyncSettings>,

    // ===== 同步加密设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_encryption: Option<SyncEncryptionSettings>,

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
    /// - macOS: "terminal" | "iterm2" | "warp" | "alacritty" | "kitty" | "ghostty" | "otty" | "wezterm" | "kaku"
    /// - Windows: "cmd" | "powershell" | "wt" (Windows Terminal)
    /// - Linux: "gnome-terminal" | "konsole" | "xfce4-terminal" | "alacritty" | "kitty" | "ghostty"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_terminal: Option<String>,

    // ===== 本机自动迁移状态 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_migrations: Option<LocalMigrations>,

    // ===== 系统通知 / 后台健康探测 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notifications: Option<crate::services::notifications::NotificationSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_probe: Option<crate::proxy::health::HealthProbeSettings>,

    // ===== Provider API-key vault (DB-02 / PRODUCT-01) =====
    /// Keep provider API keys/tokens in the OS keychain and only placeholders
    /// in `cc-switch.db`. Opt-in, device-local (never synced). Changed only
    /// through [`set_provider_secret_vault`], which runs the data migration;
    /// whole-settings saves keep the current value.
    #[serde(default)]
    pub provider_secret_vault: bool,
    /// Keys this build does not know (written by a newer build, upstream or
    /// another fork). Kept so a load/save round trip never drops them (CCS-013).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// B6-04: an enum value this build does not know (written by a newer build or
/// another fork) falls back to the default instead of failing the whole file.
fn lenient_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value.clone()).unwrap_or_else(|err| {
        log::warn!("Unknown settings value {value}, using the default: {err}");
        T::default()
    }))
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

fn default_session_auto_sync_enabled() -> bool {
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
            session_auto_sync_enabled: true,
            enable_failover_toggle: false,
            show_profile_switcher: true,
            preserve_codex_official_auth_on_switch: false,
            unify_codex_session_history: false,
            unify_codex_migrate_existing: None,
            failover_confirmed: None,
            first_run_notice_confirmed: None,
            auto_sync_confirmed: None,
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
            pi_config_dir: None,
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
            sync_encryption: None,
            webdav_backup: None,
            backup_interval_hours: None,
            backup_retain_count: None,
            preferred_terminal: None,
            local_migrations: None,
            notifications: None,
            health_probe: None,
            provider_secret_vault: false,
            extra: serde_json::Map::new(),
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

        self.pi_config_dir = self
            .pi_config_dir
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
        let store = crate::secrets::sync_credentials::global();
        let settings = Self::load_from_path_with(store, &path);
        // CMD-04 migration: settings written by older versions (or while no
        // keychain was available) hold credentials in plaintext. Re-save once
        // so they move into the keychain; on failure they stay where they are.
        if crate::secrets::sync_credentials::has_plaintext_credentials_in(store, &settings) {
            if let Err(err) = save_settings_to_path_with(store, &settings, &path) {
                log::warn!("[Secrets] Failed to migrate sync credentials to the keychain: {err}");
            }
        }
        settings
    }

    /// 从指定路径加载设置。
    ///
    /// 文件不存在时返回默认值；文件存在但无法解析时，先把损坏文件改名为
    /// `settings.json.corrupt-<timestamp>` 保留现场（避免随后的任意一次保存
    /// 用默认值覆盖掉用户唯一的副本），记录 error 日志，再回退到默认值。
    ///
    /// Keychain-held sync credentials are resolved through `store` (the
    /// process-wide one in production; tests pass a private store, CCS-010).
    fn load_from_path_with(store: &CredentialStore<'_>, path: &Path) -> Self {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                log::error!(
                    "读取设置文件失败，将使用默认设置。路径: {}, 错误: {}",
                    path.display(),
                    err
                );
                return Self::default();
            }
        };
        match serde_json::from_str::<AppSettings>(&content)
            .or_else(|err| Self::salvage_fields(path, &content).ok_or(err))
        {
            Ok(mut settings) => {
                settings.normalize_paths();
                // CMD-04: resolve keychain-held sync credentials. Plaintext
                // credentials found on disk are moved to the keychain on the
                // next save (see `load_from_file`).
                store.internalize(&mut settings);
                settings
            }
            Err(err) => {
                match backup_corrupt_settings_file(path) {
                    Ok(backup) => {
                        log::error!(
                            "设置文件已损坏，已备份为 {} 并使用默认设置。路径: {}, 错误: {}",
                            backup.display(),
                            path.display(),
                            err
                        );
                        crate::init_status::push_startup_warning(
                            crate::init_status::StartupWarning {
                                kind: "settings_corrupt".to_string(),
                                app_type: None,
                                path: Some(backup.display().to_string()),
                                message: err.to_string(),
                            },
                        );
                    }
                    Err(backup_err) => log::error!(
                        "设置文件已损坏且备份失败，将使用默认设置。路径: {}, 解析错误: {}, 备份错误: {}",
                        path.display(),
                        err,
                        backup_err
                    ),
                }
                Self::default()
            }
        }
    }
}

impl AppSettings {
    /// B6-04: `content` is valid JSON but some field has a value of the wrong
    /// type. Keep every other field instead of resetting all settings: drop
    /// only the fields that do not parse on their own. The original file is
    /// copied to `*.corrupt-*` first (it stays in place, so a restart before
    /// the next save still reads the same file).
    fn salvage_fields(path: &Path, content: &str) -> Option<Self> {
        let serde_json::Value::Object(mut fields) = serde_json::from_str(content).ok()? else {
            return None;
        };
        let bad: Vec<String> = fields
            .iter()
            .filter(|(key, value)| {
                let mut single = serde_json::Map::new();
                single.insert((*key).clone(), (*value).clone());
                serde_json::from_value::<AppSettings>(serde_json::Value::Object(single)).is_err()
            })
            .map(|(key, _)| key.clone())
            .collect();
        if bad.is_empty() {
            return None;
        }
        for key in &bad {
            fields.remove(key);
        }
        let settings: AppSettings =
            serde_json::from_value(serde_json::Value::Object(fields)).ok()?;
        let backup = copy_corrupt_settings_file(path);
        log::error!(
            "Settings fields with invalid values were reset to their defaults: {}; original kept at {}",
            bad.join(", "),
            backup
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|e| format!("<backup failed: {e}>"))
        );
        crate::init_status::push_startup_warning(crate::init_status::StartupWarning {
            kind: "settings_corrupt".to_string(),
            app_type: None,
            path: backup.ok().map(|p| p.display().to_string()),
            message: format!("invalid settings fields reset: {}", bad.join(", ")),
        });
        Some(settings)
    }
}

fn corrupt_backup_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "settings.json".to_string());
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f");
    let mut backup = path.with_file_name(format!("{file_name}.corrupt-{ts}"));
    let mut n = 1;
    while backup.exists() {
        backup = path.with_file_name(format!("{file_name}.corrupt-{ts}-{n}"));
        n += 1;
    }
    backup
}

/// Copy (not move) the settings file to `<name>.corrupt-<timestamp>`.
fn copy_corrupt_settings_file(path: &Path) -> std::io::Result<PathBuf> {
    let backup = corrupt_backup_path(path);
    fs::copy(path, &backup)?;
    Ok(backup)
}

/// 把无法解析的设置文件改名为 `<name>.corrupt-<timestamp>`，返回备份路径。
fn backup_corrupt_settings_file(path: &Path) -> std::io::Result<PathBuf> {
    let backup = corrupt_backup_path(path);
    fs::rename(path, &backup)?;
    Ok(backup)
}

fn save_settings_file(settings: &AppSettings) -> Result<(), AppError> {
    let Some(path) = AppSettings::settings_path() else {
        return Err(AppError::Config("无法获取用户主目录".to_string()));
    };
    if CREDENTIALS_EXPORTED.load(std::sync::atomic::Ordering::SeqCst) {
        return write_settings_with_plaintext_credentials(settings, &path).map(|_| ());
    }
    save_settings_to_path(settings, &path)
}

/// 原子写入设置文件：先写同目录临时文件（unix 上 0600）并 fsync，再 rename 覆盖。
/// 崩溃/断电/磁盘满时磁盘上只会是完整的旧文件或完整的新文件。
fn save_settings_to_path(settings: &AppSettings, path: &Path) -> Result<(), AppError> {
    save_settings_to_path_with(crate::secrets::sync_credentials::global(), settings, path)
}

/// [`save_settings_to_path`] storing sync credentials through `store` (tests
/// pass a private store so they never touch the process-wide one, CCS-010).
fn save_settings_to_path_with(
    store: &CredentialStore<'_>,
    settings: &AppSettings,
    path: &Path,
) -> Result<(), AppError> {
    let mut normalized = settings.clone();
    normalized.normalize_paths();
    // CMD-04: keep sync credentials out of settings.json when a keychain is available.
    store.externalize(&mut normalized);
    write_settings_json(&normalized, path)
}

/// Write `settings` to `path` with the sync credentials in plaintext and their
/// keychain flags cleared, so a build without keychain support (upstream, or
/// an older release) can read them (CCS-024). Keychain entries are kept. A
/// secret whose keychain read failed (empty in memory) keeps its flag, so the
/// stored entry is never orphaned.
fn write_settings_with_plaintext_credentials(
    settings: &AppSettings,
    path: &Path,
) -> Result<usize, AppError> {
    let mut plain = settings.clone();
    plain.normalize_paths();
    let mut exported = 0;
    let mut clear = |value: &str, flag: &mut bool| {
        if !value.is_empty() {
            *flag = false;
            exported += 1;
        }
    };
    if let Some(sync) = plain.webdav_sync.as_mut() {
        clear(&sync.password, &mut sync.password_in_keychain);
    }
    if let Some(s3) = plain.s3_sync.as_mut() {
        clear(&s3.secret_access_key, &mut s3.secret_in_keychain);
    }
    if let Some(enc) = plain.sync_encryption.as_mut() {
        clear(&enc.passphrase, &mut enc.passphrase_in_keychain);
    }
    write_settings_json(&plain, path)?;
    Ok(exported)
}

/// Set by [`export_sync_credentials_to_file`]: until the app restarts, every
/// save keeps the sync credentials in settings.json, so the exported copy is
/// not blanked again by the next sync-status save (CCS-024). On the next start
/// the plaintext credentials move back into the keychain as usual.
static CREDENTIALS_EXPORTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Escape hatch before switching to a build without keychain support
/// (CCS-024): write the WebDAV password, S3 secret and sync passphrase back
/// into settings.json. Returns how many credentials were written.
pub fn export_sync_credentials_to_file() -> Result<usize, AppError> {
    let Some(path) = AppSettings::settings_path() else {
        return Err(AppError::Config("无法获取用户主目录".to_string()));
    };
    let guard = settings_write_guard();
    let exported = write_settings_with_plaintext_credentials(&guard, &path)?;
    CREDENTIALS_EXPORTED.store(true, std::sync::atomic::Ordering::SeqCst);
    log::info!("[Secrets] Exported {exported} sync credential(s) to settings.json on request");
    Ok(exported)
}

/// Serialize `settings` as-is to `path`, atomically and owner-only.
fn write_settings_json(settings: &AppSettings, path: &Path) -> Result<(), AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Config("无效的设置文件路径".to_string()))?;
    fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;

    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| AppError::JsonSerialize { source: e })?;

    // 共享 config::atomic_write_private：同目录临时文件 + fsync + 原子替换（0600），
    // Windows 上带 ReplaceFileW 重试，后续的写入回退修复也会自动生效。
    crate::config::atomic_write_private(path, json.as_bytes())?;

    #[cfg(unix)]
    {
        // 尽力 fsync 目录，确保 rename 本身落盘。
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }

    Ok(())
}

static SETTINGS_STORE: OnceLock<RwLock<AppSettings>> = OnceLock::new();

fn settings_store() -> &'static RwLock<AppSettings> {
    SETTINGS_STORE.get_or_init(|| RwLock::new(AppSettings::load_from_file()))
}

pub(crate) fn resolve_override_path(raw: &str) -> PathBuf {
    crate::config::expand_tilde(raw)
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
    if let Some(enc) = &mut settings.sync_encryption {
        enc.passphrase.clear();
    }
    settings.webdav_backup = None;
    settings
}

fn settings_write_guard() -> std::sync::RwLockWriteGuard<'static, AppSettings> {
    settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    })
}

/// 整体替换设置。写锁在落盘前获取，保证与其他写入者（`mutate_settings`、
/// `update_settings_with`）串行，内存与文件不会交错成不同版本。
pub fn update_settings(mut new_settings: AppSettings) -> Result<(), AppError> {
    new_settings.normalize_paths();
    let mut guard = settings_write_guard();
    // The vault flag only changes together with its data migration.
    new_settings.provider_secret_vault = guard.provider_secret_vault;
    save_settings_file(&new_settings)?;
    *guard = new_settings;
    Ok(())
}

/// 在同一把写锁内完成 读取-合并-写入：`build` 拿到当前设置并返回要保存的新设置，
/// 返回保存前的旧设置（供调用方比较或回滚）。这样并发的 `set_current_provider`、
/// 同步状态更新等写入不会插入到读取与写入之间而被旧值覆盖。
pub fn update_settings_with<F>(build: F) -> Result<AppSettings, AppError>
where
    F: FnOnce(&AppSettings) -> AppSettings,
{
    let mut guard = settings_write_guard();
    let previous = guard.clone();
    let mut next = build(&previous);
    next.normalize_paths();
    // The vault flag only changes together with its data migration.
    next.provider_secret_vault = previous.provider_secret_vault;
    save_settings_file(&next)?;
    *guard = next;
    Ok(previous)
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

/// Whether the provider API-key vault is switched on for this device.
pub fn provider_secret_vault_enabled() -> bool {
    get_settings().provider_secret_vault
}

/// Persist the provider API-key vault flag. Callers must run the matching
/// data migration (`crate::secrets::provider_vault_admin`).
#[cfg_attr(test, allow(dead_code))]
pub fn set_provider_secret_vault(enabled: bool) -> Result<(), AppError> {
    let mut guard = settings_write_guard();
    let mut next = guard.clone();
    next.provider_secret_vault = enabled;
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
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    *guard = fresh_settings;
    Ok(())
}

pub fn get_claude_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .claude_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_codex_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .codex_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_gemini_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .gemini_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_grok_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .grok_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_opencode_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .opencode_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_openclaw_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .openclaw_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_hermes_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None; // TEST-09: thread-isolated tests ignore shared overrides
    }
    let settings = settings_store().read().ok()?;
    settings
        .hermes_config_dir
        .as_ref()
        .map(|p| resolve_override_path(p))
}

pub fn get_pi_override_dir() -> Option<PathBuf> {
    if crate::config::thread_isolated() {
        return None;
    }
    let settings = settings_store().read().ok()?;
    settings
        .pi_config_dir
        .as_ref()
        .map(|path| resolve_override_path(path))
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
        AppType::Pi => None,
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
        AppType::Pi => {}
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
        // 2. 验证该 ID 在数据库中存在
        let providers = db.get_all_providers(app_type.as_str())?;
        if providers.contains_key(&local_id) {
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

/// Retry keychain reads of sync credentials that failed earlier (P1-21,
/// CCS-046): cheap when nothing is pending.
pub(crate) fn resolve_unresolved_credentials_in(
    store: &crate::secrets::sync_credentials::CredentialStore<'_>,
    settings: &RwLock<AppSettings>,
) {
    if !store.has_unresolved() {
        return;
    }
    if let Ok(mut current) = settings.write() {
        store.resolve_unresolved(&mut current);
    }
}

fn resolve_unresolved_credentials() {
    resolve_unresolved_credentials_in(crate::secrets::sync_credentials::global(), settings_store());
}

/// 获取 WebDAV 同步设置
pub fn get_webdav_sync_settings() -> Option<WebDavSyncSettings> {
    resolve_unresolved_credentials();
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

// ===== S3 同步设置管理函数 =====

pub fn get_s3_sync_settings() -> Option<S3SyncSettings> {
    resolve_unresolved_credentials();
    settings_store().read().ok()?.s3_sync.clone()
}

pub fn set_s3_sync_settings(settings: Option<S3SyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.s3_sync = settings;
    })
}

/// Current sync encryption settings (in memory, with the real passphrase).
pub fn get_sync_encryption_settings() -> Option<SyncEncryptionSettings> {
    resolve_unresolved_credentials();
    settings_store().read().ok()?.sync_encryption.clone()
}

/// Replace the sync encryption settings (`None` disables encryption).
pub fn set_sync_encryption_settings(
    settings: Option<SyncEncryptionSettings>,
) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.sync_encryption = settings;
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
    use crate::secrets::{MemoryBackend, SecretBackend};

    /// A credential store private to the current test thread (CCS-010): unit
    /// tests never read or write the process-wide store, so a concurrent test
    /// saving settings without a sync section cannot delete another test's
    /// keychain entries.
    fn test_store() -> &'static CredentialStore<'static> {
        thread_local! {
            static STORE: &'static CredentialStore<'static> = {
                let backend: &'static MemoryBackend = Box::leak(Box::new(MemoryBackend::new()));
                Box::leak(Box::new(CredentialStore::new(backend)))
            };
        }
        STORE.with(|store| *store)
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

    #[test]
    fn override_paths_expand_windows_style_tilde_separators() {
        let home = crate::config::get_home_dir();
        assert_eq!(
            resolve_override_path(r"~\pi\agent"),
            home.join("pi").join("agent")
        );
    }

    #[test]
    fn auto_sync_confirmed_round_trips_through_camel_case_json() {
        let parsed: AppSettings = serde_json::from_value(serde_json::json!({
            "autoSyncConfirmed": true
        }))
        .expect("parse settings");
        assert_eq!(parsed.auto_sync_confirmed, Some(true));

        let value = serde_json::to_value(&parsed).expect("serialize settings");
        assert_eq!(
            value.get("autoSyncConfirmed"),
            Some(&serde_json::json!(true))
        );

        // 旧文件没有该字段仍可加载，且不会写出 null
        let old: AppSettings = serde_json::from_value(serde_json::json!({
            "showInTray": false
        }))
        .expect("parse old settings");
        assert_eq!(old.auto_sync_confirmed, None);
        let value = serde_json::to_value(&old).expect("serialize old settings");
        assert!(value.get("autoSyncConfirmed").is_none());
    }

    #[test]
    fn settings_file_save_and_load_round_trip_new_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(".cc-switch").join("settings.json");
        let settings = AppSettings {
            auto_sync_confirmed: Some(true),
            language: Some("ja".to_string()),
            current_provider_hermes: Some("h1".to_string()),
            ..AppSettings::default()
        };

        save_settings_to_path_with(test_store(), &settings, &path).expect("save settings");
        let loaded = AppSettings::load_from_path_with(test_store(), &path);

        assert_eq!(loaded.auto_sync_confirmed, Some(true));
        assert_eq!(loaded.language.as_deref(), Some("ja"));
        assert_eq!(loaded.current_provider_hermes.as_deref(), Some("h1"));

        // 原子写入不应留下临时文件
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n != "settings.json")
            .collect();
        assert!(leftovers.is_empty(), "unexpected files: {leftovers:?}");
    }

    /// CCS-013: keys this build does not know (written by upstream, another
    /// fork or a newer build) survive a load/save round trip unchanged, at
    /// the top level and inside the WebDAV and S3 sections.
    #[test]
    fn settings_file_round_trips_unknown_keys() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let original = serde_json::json!({
            "showInTray": false,
            "futureTopLevel": {"nested": [1, 2, 3], "flag": true},
            "anotherForkKey": "keep-me",
            "webdavSync": {
                "baseUrl": "https://dav.example.com",
                "username": "alice",
                "futureWebdavKey": 42
            },
            "s3Sync": {
                "bucket": "bucket",
                "region": "us-east-1",
                "futureS3Key": {"mode": "strict"}
            }
        });
        fs::write(&path, serde_json::to_string_pretty(&original).unwrap()).unwrap();

        let loaded = AppSettings::load_from_path_with(test_store(), &path);
        assert_eq!(
            loaded.extra.get("anotherForkKey"),
            Some(&serde_json::json!("keep-me"))
        );
        save_settings_to_path_with(test_store(), &loaded, &path).expect("save settings");

        let saved: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["showInTray"], serde_json::json!(false));
        assert_eq!(saved["futureTopLevel"], original["futureTopLevel"]);
        assert_eq!(saved["anotherForkKey"], original["anotherForkKey"]);
        assert_eq!(
            saved["webdavSync"]["futureWebdavKey"],
            serde_json::json!(42)
        );
        assert_eq!(
            saved["webdavSync"]["baseUrl"],
            original["webdavSync"]["baseUrl"]
        );
        assert_eq!(
            saved["s3Sync"]["futureS3Key"],
            original["s3Sync"]["futureS3Key"]
        );

        // A second round trip changes nothing.
        let reloaded = AppSettings::load_from_path_with(test_store(), &path);
        save_settings_to_path_with(test_store(), &reloaded, &path).expect("save again");
        let again: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(again, saved);
    }

    #[cfg(unix)]
    #[test]
    fn settings_file_is_written_with_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        save_settings_to_path_with(test_store(), &AppSettings::default(), &path)
            .expect("first save");
        save_settings_to_path_with(test_store(), &AppSettings::default(), &path)
            .expect("overwrite save");

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    /// CMD-04: with a keychain (an in-memory backend private to this test, so
    /// concurrent settings tests cannot delete its entries, CCS-010),
    /// settings.json holds no sync credential, and loading restores them.
    #[test]
    fn settings_file_keeps_sync_credentials_in_keychain() {
        let backend = MemoryBackend::new();
        let store = CredentialStore::new(&backend);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let settings = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "webdav-pass-123".to_string(),
                ..WebDavSyncSettings::default()
            }),
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                region: "us-east-1".to_string(),
                access_key_id: "AKID".to_string(),
                secret_access_key: "s3-secret-456".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };
        save_settings_to_path_with(&store, &settings, &path).expect("save");

        let on_disk = fs::read_to_string(&path).unwrap();
        assert!(!on_disk.contains("webdav-pass-123"), "{on_disk}");
        assert!(!on_disk.contains("s3-secret-456"), "{on_disk}");

        let loaded = AppSettings::load_from_path_with(&store, &path);
        assert_eq!(loaded.webdav_sync.unwrap().password, "webdav-pass-123");
        assert_eq!(loaded.s3_sync.unwrap().secret_access_key, "s3-secret-456");
    }

    /// CCS-024: the export action puts keychain-held credentials back into
    /// settings.json in plaintext, readable by a build without keychain
    /// support, and keeps the keychain entries.
    #[test]
    fn export_restores_plaintext_credentials_into_settings_file() {
        let backend = MemoryBackend::new();
        let store = CredentialStore::new(&backend);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let settings = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "webdav-pass-123".to_string(),
                ..WebDavSyncSettings::default()
            }),
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                region: "us-east-1".to_string(),
                access_key_id: "AKID".to_string(),
                secret_access_key: "s3-secret-456".to_string(),
                ..S3SyncSettings::default()
            }),
            sync_encryption: Some(SyncEncryptionSettings {
                enabled: true,
                passphrase: "pass-789".to_string(),
                passphrase_in_keychain: false,
            }),
            ..AppSettings::default()
        };
        save_settings_to_path_with(&store, &settings, &path).expect("save");
        assert!(!fs::read_to_string(&path)
            .unwrap()
            .contains("webdav-pass-123"));
        let loaded = AppSettings::load_from_path_with(&store, &path);

        let exported = write_settings_with_plaintext_credentials(&loaded, &path).expect("export");
        assert_eq!(exported, 3);
        let on_disk: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk["webdavSync"]["password"], "webdav-pass-123");
        assert_eq!(on_disk["s3Sync"]["secretAccessKey"], "s3-secret-456");
        assert_eq!(on_disk["syncEncryption"]["passphrase"], "pass-789");
        assert!(on_disk["webdavSync"].get("passwordInKeychain").is_none());
        assert!(on_disk["s3Sync"].get("secretInKeychain").is_none());
        assert!(on_disk["syncEncryption"]
            .get("passphraseInKeychain")
            .is_none());

        // A build without keychain support reads the plaintext file as is.
        let plain: AppSettings = serde_json::from_value(on_disk).unwrap();
        assert_eq!(plain.webdav_sync.unwrap().password, "webdav-pass-123");
        // The keychain still holds the entries.
        assert_eq!(
            backend
                .get(crate::secrets::sync_credentials::WEBDAV_PASSWORD_ACCOUNT)
                .unwrap()
                .as_deref(),
            Some("webdav-pass-123")
        );
    }

    /// CCS-024: a credential whose keychain read failed (empty in memory) keeps
    /// its keychain flag on export, so the stored entry is not orphaned.
    #[test]
    fn export_keeps_the_flag_of_an_unresolved_credential() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let settings = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                password_in_keychain: true,
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };
        assert_eq!(
            write_settings_with_plaintext_credentials(&settings, &path).unwrap(),
            0
        );
        let on_disk: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk["webdavSync"]["passwordInKeychain"], true);
    }

    /// CCS-010 regression: saving settings without a WebDAV section through one
    /// store deletes that store's keychain entry only, never another store's.
    #[test]
    fn saving_without_sync_config_does_not_touch_another_stores_keychain() {
        let backend_a = MemoryBackend::new();
        let store_a = CredentialStore::new(&backend_a);
        let backend_b = MemoryBackend::new();
        let store_b = CredentialStore::new(&backend_b);
        let dir = tempfile::tempdir().expect("tempdir");
        let path_a = dir.path().join("a.json");
        let path_b = dir.path().join("b.json");

        let with_webdav = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "webdav-pass-123".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };
        save_settings_to_path_with(&store_b, &with_webdav, &path_b).expect("save b");
        save_settings_to_path_with(&store_a, &with_webdav, &path_a).expect("save a");
        // Store A clears its WebDAV config: its entry goes, B's stays.
        save_settings_to_path_with(&store_a, &AppSettings::default(), &path_a).expect("clear a");
        assert_eq!(
            backend_a
                .get(crate::secrets::sync_credentials::WEBDAV_PASSWORD_ACCOUNT)
                .unwrap(),
            None
        );

        let loaded = AppSettings::load_from_path_with(&store_b, &path_b);
        assert_eq!(loaded.webdav_sync.unwrap().password, "webdav-pass-123");
    }

    #[test]
    fn corrupt_settings_file_is_backed_up_instead_of_silently_replaced() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let corrupt = "{\"language\": \"ja\", \"showInTray\": tru";
        fs::write(&path, corrupt).unwrap();

        let loaded = AppSettings::load_from_path_with(test_store(), &path);
        assert_eq!(loaded.language, None, "falls back to defaults");

        assert!(!path.exists(), "corrupt file must be moved aside");
        let backups: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("settings.json.corrupt-")
            })
            .collect();
        assert_eq!(backups.len(), 1, "exactly one corrupt backup");
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), corrupt);

        // 之后的保存不会覆盖备份
        save_settings_to_path_with(test_store(), &loaded, &path).expect("save defaults");
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), corrupt);
    }

    fn corrupt_backups_in(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("settings.json.corrupt-")
            })
            .collect()
    }

    /// B6-04 / CCS-061: an enum value this build does not know resets only
    /// that field, not every setting.
    #[test]
    fn ccs061_unknown_enum_values_keep_the_other_settings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"language":"ja","showInTray":false,"skillSyncMethod":"hardlink","skillStorageLocation":"cloud"}"#,
        )
        .unwrap();

        let loaded = AppSettings::load_from_path_with(test_store(), &path);
        assert_eq!(loaded.language.as_deref(), Some("ja"));
        assert!(!loaded.show_in_tray);
        assert_eq!(loaded.skill_sync_method, SyncMethod::Auto);
        assert_eq!(
            loaded.skill_storage_location,
            SkillStorageLocation::CcSwitch
        );
        assert!(path.exists());
        assert!(corrupt_backups_in(dir.path()).is_empty());
    }

    /// B6-04 / CCS-061: a field with a value of the wrong type is reset on
    /// its own; the other fields survive and the original bytes are kept in
    /// a `*.corrupt-*` copy (the file itself stays in place).
    #[test]
    fn ccs061_wrongly_typed_field_resets_only_that_field() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let original = r#"{"language":"ja","showInTray":"yes","backupRetainCount":7}"#;
        fs::write(&path, original).unwrap();

        let loaded = AppSettings::load_from_path_with(test_store(), &path);
        assert_eq!(loaded.language.as_deref(), Some("ja"));
        assert_eq!(loaded.backup_retain_count, Some(7));
        assert!(loaded.show_in_tray, "falls back to the default");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let backups = corrupt_backups_in(dir.path());
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), original);
    }

    /// CCS-061: a truncated settings.json is moved to `*.corrupt-*`, and its
    /// bytes survive the settings writes startup performs afterwards.
    #[test]
    #[serial_test::serial]
    fn ccs061_truncated_settings_survive_startup_writes() {
        let home = tempfile::tempdir().expect("tempdir");
        let original_test_home = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let dir = home.path().join(".cc-switch");
        fs::create_dir_all(&dir).unwrap();
        let truncated = "{\"language\": \"ja\", \"currentProviderClaude\": \"a";
        fs::write(dir.join("settings.json"), truncated).unwrap();

        reload_settings().expect("reload settings");
        // What startup migrations do next: pointer, marker and full writes.
        set_current_provider(&AppType::Claude, Some("p1")).expect("set current");
        mark_codex_provider_template_migrated(CodexProviderTemplateMigration {
            completed_at: "now".to_string(),
            migrated_provider_ids: Vec::new(),
        })
        .expect("mark migrated");
        update_settings(get_settings()).expect("update settings");
        reload_settings().expect("reload settings");

        let backups = corrupt_backups_in(&dir);
        assert_eq!(backups.len(), 1, "exactly one corrupt backup");
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), truncated);
        assert_eq!(
            get_settings().current_provider_claude.as_deref(),
            Some("p1")
        );

        match original_test_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        reload_settings().expect("reload settings");
    }

    /// CCS-061: concurrent full replaces (update_settings) and pointer writes
    /// (set_current_provider) leave settings.json and memory identical.
    #[test]
    #[serial_test::serial]
    fn ccs061_concurrent_update_and_switch_keep_file_and_memory_identical() {
        use std::sync::{Arc, Barrier};
        let home = tempfile::tempdir().expect("tempdir");
        let original_test_home = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        reload_settings().expect("reload settings");

        let barrier = Arc::new(Barrier::new(2));
        let b1 = barrier.clone();
        let saver = std::thread::spawn(move || {
            b1.wait();
            for i in 0..50 {
                let next = AppSettings {
                    backup_retain_count: Some(i + 1),
                    ..get_settings()
                };
                update_settings(next).expect("update settings");
            }
        });
        let b2 = barrier.clone();
        let switcher = std::thread::spawn(move || {
            b2.wait();
            for i in 0..50 {
                set_current_provider(&AppType::Claude, Some(&format!("p{i}")))
                    .expect("switch provider");
            }
        });
        saver.join().unwrap();
        switcher.join().unwrap();

        let in_memory = serde_json::to_value(get_settings()).unwrap();
        reload_settings().expect("reload settings");
        let on_disk = serde_json::to_value(get_settings()).unwrap();
        assert_eq!(in_memory, on_disk);

        match original_test_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        reload_settings().expect("reload settings");
    }

    #[test]
    fn missing_settings_file_loads_defaults_without_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");

        let loaded = AppSettings::load_from_path_with(test_store(), &path);
        assert!(loaded.show_in_tray);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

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
    /// Auto upload found a remote snapshot this device has not seen and was skipped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remote_conflict: bool,
    /// Entries of the snapshot this device last uploaded or applied; `None`
    /// until it first syncs with the current remote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_live_ids: Option<SyncedLiveIds>,
}

impl WebDavSyncStatus {
    /// Forget everything known about the remote snapshot (used when the remote target changes).
    pub fn clear_remote_tracking(&mut self) {
        self.last_remote_etag = None;
        self.last_local_manifest_hash = None;
        self.last_remote_manifest_hash = None;
        self.remote_conflict = false;
        self.synced_live_ids = None;
    }
}

/// MCP server and additive-app provider ids of a synced snapshot. A download
/// removes from the live configs only entries the previous sync had: anything
/// else never came from the remote, e.g. servers this device imported from
/// its own live configs (CCS-205 follow-up).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedLiveIds {
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Provider ids per additive app (`opencode`, `openclaw`, `hermes`).
    #[serde(default)]
    pub providers: std::collections::BTreeMap<String, Vec<String>>,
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
    /// 显式允许对非回环主机使用明文 http。`None` 表示旧版配置（尚未迁移）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_insecure_http: Option<bool>,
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
            allow_insecure_http: None,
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
        crate::services::webdav::parse_base_url_checked(
            &self.base_url,
            self.allow_insecure_http.unwrap_or(false),
        )?;
        Ok(())
    }

    /// 旧版配置（无 allow_insecure_http 字段）迁移：已在用 http 的配置自动允许，
    /// 以免现有局域网同步在升级后中断。
    fn migrate_insecure_http_flag(&mut self) {
        if self.allow_insecure_http.is_none() {
            self.allow_insecure_http = Some(crate::services::webdav::is_insecure_http_url(
                &self.base_url,
            ));
        }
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

    /// Whether both settings point at the same remote snapshot location.
    pub fn same_remote_target(&self, other: &Self) -> bool {
        self.base_url == other.base_url
            && self.remote_root == other.remote_root
            && self.profile == other.profile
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
    /// 显式允许对非回环主机使用明文 http 端点。`None` 表示旧版配置（尚未迁移）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_insecure_http: Option<bool>,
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
            allow_insecure_http: None,
            status: WebDavSyncStatus::default(),
        }
    }
}

impl S3SyncSettings {
    /// 旧版配置迁移，见 [`WebDavSyncSettings::migrate_insecure_http_flag`]。
    fn migrate_insecure_http_flag(&mut self) {
        if self.allow_insecure_http.is_none() {
            self.allow_insecure_http = Some(crate::services::s3::is_insecure_http_endpoint(
                &self.endpoint,
            ));
        }
    }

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
        let fields = [
            ("bucket", &self.bucket),
            ("region", &self.region),
            ("access_key_id", &self.access_key_id),
            ("secret_access_key", &self.secret_access_key),
            ("endpoint", &self.endpoint),
            ("remote_root", &self.remote_root),
            ("profile", &self.profile),
        ];
        for (name, value) in fields {
            if value.chars().any(char::is_control) {
                return Err(crate::error::AppError::localized(
                    "s3.field.control_chars",
                    format!("S3 设置字段 {name} 包含控制字符"),
                    format!("S3 setting {name} contains control characters."),
                ));
            }
        }
        for (name, value) in [
            ("remote_root", &self.remote_root),
            ("profile", &self.profile),
        ] {
            if value.split('/').any(|seg| seg == "." || seg == "..") {
                return Err(crate::error::AppError::localized(
                    "s3.path.dot_segment",
                    format!("S3 设置字段 {name} 不能包含 \".\" 或 \"..\" 路径段"),
                    format!("S3 setting {name} must not contain \".\" or \"..\" path segments."),
                ));
            }
        }
        crate::services::s3::ensure_endpoint_transport_allowed(
            &self.endpoint,
            self.allow_insecure_http.unwrap_or(false),
        )?;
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

    /// Whether both settings point at the same remote snapshot location.
    pub fn same_remote_target(&self, other: &Self) -> bool {
        self.bucket == other.bucket
            && self.region == other.region
            && self.endpoint == other.endpoint
            && self.remote_root == other.remote_root
            && self.profile == other.profile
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
    /// User accepted the WebDAV auto-sync traffic warning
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
    /// 未知值（例如新版本写入的取值）回退为默认值，而不是让整个文件解析失败。
    #[serde(default, deserialize_with = "deserialize_lenient_or_default")]
    pub skill_sync_method: SyncMethod,
    /// Skill 存储位置：cc_switch（默认）或 unified（~/.agents/skills/）
    #[serde(default, deserialize_with = "deserialize_lenient_or_default")]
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

/// 宽松反序列化：值无法识别时（如降级后遇到新版本写入的枚举值）记录警告并使用默认值，
/// 避免单个字段导致整个 settings.json 被判定为损坏。
fn deserialize_lenient_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match serde_json::from_value::<T>(value.clone()) {
        Ok(parsed) => Ok(parsed),
        Err(err) => {
            log::warn!("设置字段取值无法识别，使用默认值: {value} ({err})");
            Ok(T::default())
        }
    }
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
            sync.migrate_insecure_http_flag();
            if sync.is_empty() {
                self.webdav_sync = None;
            }
        }

        if let Some(s3) = &mut self.s3_sync {
            s3.normalize();
            s3.migrate_insecure_http_flag();
            if s3.is_empty() {
                self.s3_sync = None;
            }
        }
    }

    fn load_from_file() -> (Self, Option<SettingsLoadFailure>) {
        let Some(path) = Self::settings_path() else {
            return (Self::default(), None);
        };
        load_settings_from_path(&path)
    }
}

/// settings.json 加载失败的信息（通过 init status 报告给前端）。
///
/// 存在该状态时，所有写入 settings.json 的操作都会被拒绝，直到用户确认重置，
/// 以免用默认值覆盖仍可手动恢复的原文件。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SettingsLoadFailure {
    /// settings.json 路径
    pub path: String,
    /// 损坏文件的副本路径（settings.json.corrupt-<ts>）；复制失败或文件不可读时为 None
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
    /// 解析/读取错误
    pub error: String,
}

/// 从指定路径加载设置。文件不存在时返回默认值；无法读取或解析时返回默认值以及失败信息，
/// 并（在可读时）将原文件复制为 `settings.json.corrupt-<ts>`。
fn load_settings_from_path(path: &Path) -> (AppSettings, Option<SettingsLoadFailure>) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return (AppSettings::default(), None);
        }
        Err(err) => {
            log::error!(
                "读取设置文件失败，将在本次会话中使用默认设置且不写回。路径: {}, 错误: {}",
                path.display(),
                err
            );
            return (
                AppSettings::default(),
                Some(SettingsLoadFailure {
                    path: path.display().to_string(),
                    backup_path: None,
                    error: err.to_string(),
                }),
            );
        }
    };

    match serde_json::from_slice::<AppSettings>(&bytes) {
        Ok(mut settings) => {
            settings.normalize_paths();
            (settings, None)
        }
        Err(err) => {
            let backup = backup_corrupt_settings_once(path, &bytes);
            log::error!(
                "解析设置文件失败，将在本次会话中使用默认设置且不写回。路径: {}, 备份: {}, 错误: {}",
                path.display(),
                backup
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "<none>".to_string()),
                err
            );
            (
                AppSettings::default(),
                Some(SettingsLoadFailure {
                    path: path.display().to_string(),
                    backup_path: backup.map(|p| p.display().to_string()),
                    error: err.to_string(),
                }),
            )
        }
    }
}

/// Copy a corrupt settings file once per distinct content (CCS-189): every
/// import/sync/restore reloads settings, and while the file stays broken each
/// reload (or app start) would otherwise leave another copy (possibly holding
/// sync credentials) and replace the backup path reported to the user. An
/// existing `<name>.corrupt-*` sibling with identical bytes is reused instead.
fn backup_corrupt_settings_once(path: &Path, bytes: &[u8]) -> Option<PathBuf> {
    if let Some(existing) = find_identical_corrupt_backup(path, bytes) {
        return Some(existing);
    }
    backup_corrupt_settings(path)
}

fn find_identical_corrupt_backup(path: &Path, bytes: &[u8]) -> Option<PathBuf> {
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let prefix = format!("{file_name}.corrupt-");
    let dir = path.parent()?;
    let mut matches: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .map(|entry| entry.path())
        .filter(|candidate| {
            fs::metadata(candidate).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                && fs::read(candidate).is_ok_and(|content| content == bytes)
        })
        .collect();
    // Timestamped names sort chronologically; report the newest copy.
    matches.sort();
    matches.pop()
}

/// 将损坏的设置文件复制为 `<name>.corrupt-<ts>`（0600，可能包含同步凭据）
fn backup_corrupt_settings(path: &Path) -> Option<PathBuf> {
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f");
    let backup = path.with_file_name(format!("{file_name}.corrupt-{ts}"));
    match crate::config::copy_file_private(path, &backup) {
        Ok(()) => Some(backup),
        Err(err) => {
            log::error!("备份损坏的设置文件失败: {err}");
            None
        }
    }
}

static SETTINGS_LOAD_FAILURE: RwLock<Option<SettingsLoadFailure>> = RwLock::new(None);

fn set_settings_load_failure(failure: Option<SettingsLoadFailure>) {
    let mut guard = SETTINGS_LOAD_FAILURE
        .write()
        .unwrap_or_else(|e| e.into_inner());
    *guard = failure;
}

/// 获取 settings.json 的加载失败信息（若有）。
pub fn get_settings_load_failure() -> Option<SettingsLoadFailure> {
    // 确保设置已加载（失败状态在首次加载时确定）
    let _ = settings_store();
    SETTINGS_LOAD_FAILURE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// 用户确认后重置设置：解除写保护，并把当前（默认）设置写回 settings.json。
/// 损坏文件的副本保留在 `settings.json.corrupt-*`。
///
/// `launch_on_startup` is the OS autostart state when it could be read: the OS
/// entry is the source of truth (CCS-175), and the defaults' `false` would
/// make the next startup reconcile delete the user's entry (CCS-281).
pub fn reset_settings_after_load_failure(launch_on_startup: Option<bool>) -> Result<(), AppError> {
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    if let Some(enabled) = launch_on_startup {
        guard.launch_on_startup = enabled;
    }
    set_settings_load_failure(None);
    save_settings_file(&guard)?;
    log::info!("用户已确认重置设置，settings.json 已写入默认设置");
    Ok(())
}

fn save_settings_file(settings: &AppSettings) -> Result<(), AppError> {
    let Some(path) = AppSettings::settings_path() else {
        return Err(AppError::Config("无法获取用户主目录".to_string()));
    };
    let failure = SETTINGS_LOAD_FAILURE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    write_settings_to_path(&path, settings, failure.as_ref(), &mut |from, to| {
        fs::rename(from, to)
    })
}

/// 原子写入设置文件（临时文件 0600 + fsync + rename）。
/// 若加载阶段失败且用户尚未确认重置，则拒绝写入，保留原文件。
fn write_settings_to_path(
    path: &Path,
    settings: &AppSettings,
    load_failure: Option<&SettingsLoadFailure>,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), AppError> {
    if let Some(failure) = load_failure {
        return Err(AppError::localized(
            "settings.load_failed_write_blocked",
            format!(
                "设置文件加载失败，已暂停写入以保护原文件（{}）。请在提示中确认重置设置后再试。",
                failure.path
            ),
            format!(
                "settings.json failed to load, so writes are paused to protect the original file ({}). Reset the settings from the notice and try again.",
                failure.path
            ),
        ));
    }

    let mut normalized = settings.clone();
    normalized.normalize_paths();
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_private_with_rename(path, json.as_bytes(), rename)
}

static SETTINGS_STORE: OnceLock<RwLock<AppSettings>> = OnceLock::new();

fn settings_store() -> &'static RwLock<AppSettings> {
    SETTINGS_STORE.get_or_init(|| {
        let (settings, failure) = AppSettings::load_from_file();
        set_settings_load_failure(failure);
        RwLock::new(settings)
    })
}

fn resolve_override_path(raw: &str) -> PathBuf {
    crate::config::resolve_home_relative_path(raw)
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

pub fn update_settings(mut new_settings: AppSettings) -> Result<(), AppError> {
    new_settings.normalize_paths();
    // 先拿写锁再写文件：与 mutate_settings 并发时文件与内存保持一致
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    save_settings_file(&new_settings)?;
    *guard = new_settings;
    Ok(())
}

/// Replace the settings with `build(current)` while holding the write lock for
/// the whole read-merge-write, so a concurrent `mutate_settings` (current
/// provider, migration markers, sync status) is never lost or replayed.
/// Returns `(previous, saved)`.
pub fn replace_settings_with<F>(build: F) -> Result<(AppSettings, AppSettings), AppError>
where
    F: FnOnce(&AppSettings) -> Result<AppSettings, AppError>,
{
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    let previous = guard.clone();
    let mut next = build(&previous)?;
    next.normalize_paths();
    save_settings_file(&next)?;
    *guard = next.clone();
    Ok((previous, next))
}

/// Persist `launch_on_startup`; the OS autostart entry is the source of truth
/// and callers only record what the OS accepted (CCS-175). While a settings
/// load failure blocks writes the value is kept in memory, so the setting
/// still matches the OS entry the caller already changed (CCS-281).
pub fn set_launch_on_startup(enabled: bool) -> Result<(), AppError> {
    mutate_settings_in_memory_if_blocked(|s| s.launch_on_startup = enabled)
}

fn mutate_settings<F>(mutator: F) -> Result<(), AppError>
where
    F: FnOnce(&mut AppSettings),
{
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    let mut next = guard.clone();
    mutator(&mut next);
    next.normalize_paths();
    save_settings_file(&next)?;
    *guard = next;
    Ok(())
}

/// Like [`mutate_settings`], but for device-local runtime state (current
/// provider, launch on startup) that must keep working while a settings.json
/// load failure is pending: the change is applied in memory and the file write
/// is skipped (the corrupt file stays byte-identical). Once the user resets
/// the settings, `reset_settings_after_load_failure` persists the in-memory
/// value.
fn mutate_settings_in_memory_if_blocked<F>(mutator: F) -> Result<(), AppError>
where
    F: FnOnce(&mut AppSettings),
{
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    let mut next = guard.clone();
    mutator(&mut next);
    next.normalize_paths();
    let blocked = SETTINGS_LOAD_FAILURE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .is_some();
    if blocked {
        log::warn!("settings.json 加载失败且尚未重置，此更改仅保存在内存中");
    } else {
        save_settings_file(&next)?;
    }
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
    let mut guard = settings_store().write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    let (mut fresh_settings, failure) = AppSettings::load_from_file();
    if failure.is_some() {
        // While settings.json cannot be loaded, provider switches only live in
        // memory (CCS-102); keep them instead of resetting to the defaults.
        fresh_settings.carry_current_providers_from(&guard);
    }
    set_settings_load_failure(failure);
    *guard = fresh_settings;
    Ok(())
}

impl AppSettings {
    fn carry_current_providers_from(&mut self, previous: &AppSettings) {
        self.current_provider_claude = previous.current_provider_claude.clone();
        self.current_provider_claude_desktop = previous.current_provider_claude_desktop.clone();
        self.current_provider_codex = previous.current_provider_codex.clone();
        self.current_provider_gemini = previous.current_provider_gemini.clone();
        self.current_provider_grokbuild = previous.current_provider_grokbuild.clone();
        self.current_provider_opencode = previous.current_provider_opencode.clone();
        self.current_provider_openclaw = previous.current_provider_openclaw.clone();
        self.current_provider_hermes = previous.current_provider_hermes.clone();
    }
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
    mutate_settings_in_memory_if_blocked(|settings| match app_type {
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

/// 将系统区域标识映射为应用支持的语言码。
///
/// 镜像前端 `i18n/getInitialLanguage` 的判定顺序，确保首次安装
/// （`settings.language` 尚未写入）时托盘语言与界面语言一致：
/// 繁中系统（zh-TW/HK/MO/Hant）→ `zh-TW`，其余 zh → `zh`，
/// 日文 → `ja`，英文 → `en`，未知区域回退到 `zh`（与前端默认一致）。
pub fn map_locale_to_language(locale: &str) -> &'static str {
    let locale = locale.to_lowercase();
    if locale == "zh" {
        "zh"
    } else if locale.starts_with("zh-tw")
        || locale.starts_with("zh-hk")
        || locale.starts_with("zh-mo")
        || locale.starts_with("zh-hant")
    {
        "zh-TW"
    } else if locale.starts_with("zh") {
        "zh"
    } else if locale.starts_with("ja") {
        "ja"
    } else if locale.starts_with("en") {
        "en"
    } else {
        "zh"
    }
}

/// 由存储的语言设置与系统区域得到实际生效的界面语言（`en`/`zh`/`zh-TW`/`ja`）：
/// 优先使用已保存的设置，否则按系统区域映射（取不到区域时为 `zh`）。
pub fn effective_language_from(stored: Option<&str>, system_locale: Option<&str>) -> String {
    match stored {
        Some(lang) => lang.to_string(),
        None => system_locale
            .map(map_locale_to_language)
            .unwrap_or("zh")
            .to_string(),
    }
}

/// The single place that decides the backend's UI language (CCS-197): the
/// saved `settings.language`, else the system locale (`sys_locale`, which
/// also works for GUI apps on macOS/Windows where `LANG` is unset). Used by
/// the tray, startup dialogs, config validation messages and every
/// `AppError::Localized` rendered for the frontend.
pub fn resolve_locale() -> String {
    effective_language_from(
        get_settings().language.as_deref(),
        sys_locale::get_locale().as_deref(),
    )
}

/// 渲染 `AppError::Localized`：后端只有简体中文与英文文案。简体中文界面用中文；
/// 繁体中文（`zh-TW`）及其余语言（含 `ja`）用英文——不给繁中用户显示简体。
pub fn localized_text<'a>(language: &str, zh: &'a str, en: &'a str) -> &'a str {
    if language == "zh" {
        zh
    } else {
        en
    }
}

/// 获取 WebDAV 同步设置
pub fn get_webdav_sync_settings() -> Option<WebDavSyncSettings> {
    settings_store().read().ok()?.webdav_sync.clone()
}

/// 保存 WebDAV 同步设置
#[cfg(test)]
pub fn set_webdav_sync_settings(settings: Option<WebDavSyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.webdav_sync = settings;
    })
}

/// Replace the WebDAV sync settings with `build(current)` inside one settings
/// write lock, so a status update from a concurrent sync (manifest hash,
/// conflict flag, last error) can never be overwritten with a stale copy.
pub fn update_webdav_sync_settings_with<F>(build: F) -> Result<(), AppError>
where
    F: FnOnce(Option<&WebDavSyncSettings>) -> Result<WebDavSyncSettings, AppError>,
{
    replace_settings_with(|current| {
        let mut next = current.clone();
        next.webdav_sync = Some(build(current.webdav_sync.as_ref())?);
        Ok(next)
    })
    .map(|_| ())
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
    settings_store().read().ok()?.s3_sync.clone()
}

#[cfg(test)]
pub fn set_s3_sync_settings(settings: Option<S3SyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.s3_sync = settings;
    })
}

/// S3 counterpart of [`update_webdav_sync_settings_with`].
pub fn update_s3_sync_settings_with<F>(build: F) -> Result<(), AppError>
where
    F: FnOnce(Option<&S3SyncSettings>) -> Result<S3SyncSettings, AppError>,
{
    replace_settings_with(|current| {
        let mut next = current.clone();
        next.s3_sync = Some(build(current.s3_sync.as_ref())?);
        Ok(next)
    })
    .map(|_| ())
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

    /// Collects the serialized field names serde's derive hands to
    /// `deserialize_struct` (rename_all already applied).
    fn serde_struct_fields<'de, T: serde::Deserialize<'de>>() -> &'static [&'static str] {
        struct FieldsProbe(std::cell::Cell<&'static [&'static str]>);
        #[derive(Debug)]
        struct Stop;
        impl std::fmt::Display for Stop {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("stop")
            }
        }
        impl std::error::Error for Stop {}
        impl serde::de::Error for Stop {
            fn custom<M: std::fmt::Display>(_msg: M) -> Self {
                Stop
            }
        }
        impl<'de> serde::Deserializer<'de> for &FieldsProbe {
            type Error = Stop;
            fn deserialize_any<V: serde::de::Visitor<'de>>(self, _v: V) -> Result<V::Value, Stop> {
                Err(Stop)
            }
            fn deserialize_struct<V: serde::de::Visitor<'de>>(
                self,
                _name: &'static str,
                fields: &'static [&'static str],
                _v: V,
            ) -> Result<V::Value, Stop> {
                self.0.set(fields);
                Err(Stop)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
                bytes byte_buf option unit unit_struct newtype_struct seq tuple
                tuple_struct map enum identifier ignored_any
            }
        }
        let probe = FieldsProbe(std::cell::Cell::new(&[]));
        let _ = T::deserialize(&probe);
        probe.0.get()
    }

    /// Field names declared in `export interface <name> { ... }` (top level only).
    fn ts_interface_fields(source: &str, name: &str) -> std::collections::BTreeSet<String> {
        let header = format!("export interface {name} {{");
        let start = source.find(&header).expect("interface not found") + header.len();
        let mut depth = 1usize;
        let mut fields = std::collections::BTreeSet::new();
        for line in source[start..].lines() {
            let trimmed = line.trim();
            if depth == 1 && !trimmed.starts_with("//") {
                if let Some((key, _)) = trimmed.split_once(':') {
                    let key = key.trim_end_matches('?').trim();
                    if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        fields.insert(key.to_string());
                    }
                }
            }
            for c in line.chars() {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            if depth == 0 {
                break;
            }
        }
        fields
    }

    /// Contract test (CCS-177): every serialized AppSettings field must be
    /// declared on the TS `Settings` type in src/types.ts, otherwise the
    /// frontend silently loses or never sends it.
    #[test]
    fn app_settings_fields_are_declared_in_ts_settings_type() {
        let rust_fields = serde_struct_fields::<AppSettings>();
        assert!(
            rust_fields.contains(&"autoSyncConfirmed"),
            "probe did not see AppSettings fields: {rust_fields:?}"
        );
        let types_ts = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/types.ts"),
        )
        .expect("read src/types.ts");
        let ts_fields = ts_interface_fields(&types_ts, "Settings");
        let missing: Vec<&str> = rust_fields
            .iter()
            .copied()
            .filter(|field| !ts_fields.contains(*field))
            .collect();
        assert!(
            missing.is_empty(),
            "AppSettings fields missing from the TS Settings type: {missing:?}"
        );
    }

    #[test]
    fn auto_sync_confirmed_round_trips() {
        let parsed: AppSettings =
            serde_json::from_value(serde_json::json!({ "autoSyncConfirmed": true })).unwrap();
        assert_eq!(parsed.auto_sync_confirmed, Some(true));
        let value = serde_json::to_value(&parsed).unwrap();
        assert_eq!(value["autoSyncConfirmed"], serde_json::json!(true));
    }
    use crate::app_config::AppType;

    /// CCS-162: a settings save racing with a sync status update must keep the
    /// newest status (the save's read-merge-write holds the settings lock).
    fn save_racing_status_update_keeps_newest_status(
        seed: impl FnOnce(),
        save: impl FnOnce(&dyn Fn()) + Send + 'static,
        update_status: impl FnOnce(WebDavSyncStatus) + Send + 'static,
        read_status: impl Fn() -> Option<WebDavSyncStatus>,
    ) {
        let _home = crate::test_support::TestHome::new();
        reload_settings().expect("reload settings");
        seed();

        let (entered_tx, entered_rx) = std::sync::mpsc::channel::<()>();
        let saver = std::thread::spawn(move || {
            save(&move || {
                let _ = entered_tx.send(());
                // Hold the merge open long enough for the status update to race.
                std::thread::sleep(std::time::Duration::from_millis(150));
            });
        });
        entered_rx.recv().expect("save entered its merge");
        let updater = std::thread::spawn(move || {
            update_status(WebDavSyncStatus {
                last_remote_manifest_hash: Some("newest".to_string()),
                remote_conflict: true,
                ..WebDavSyncStatus::default()
            });
        });
        saver.join().expect("saver");
        updater.join().expect("updater");

        let status = read_status().expect("sync settings present");
        assert_eq!(status.last_remote_manifest_hash.as_deref(), Some("newest"));
        assert!(status.remote_conflict);
    }

    fn stale_status() -> WebDavSyncStatus {
        WebDavSyncStatus {
            last_remote_manifest_hash: Some("stale".to_string()),
            ..WebDavSyncStatus::default()
        }
    }

    #[test]
    #[serial_test::serial]
    fn webdav_save_racing_status_update_keeps_newest_status() {
        save_racing_status_update_keeps_newest_status(
            || {
                set_webdav_sync_settings(Some(WebDavSyncSettings {
                    base_url: "https://dav.example.com".to_string(),
                    username: "u".to_string(),
                    status: stale_status(),
                    ..WebDavSyncSettings::default()
                }))
                .expect("seed");
            },
            |pause| {
                update_webdav_sync_settings_with(|existing| {
                    let existing = existing.cloned().expect("existing");
                    pause();
                    Ok(WebDavSyncSettings {
                        auto_sync: true,
                        ..existing
                    })
                })
                .expect("save");
            },
            |status| update_webdav_sync_status(status).expect("status"),
            || get_webdav_sync_settings().map(|s| s.status),
        );
        assert!(
            get_webdav_sync_settings().unwrap().auto_sync,
            "save applied"
        );
    }

    #[test]
    #[serial_test::serial]
    fn s3_save_racing_status_update_keeps_newest_status() {
        save_racing_status_update_keeps_newest_status(
            || {
                set_s3_sync_settings(Some(S3SyncSettings {
                    bucket: "b".to_string(),
                    status: stale_status(),
                    ..S3SyncSettings::default()
                }))
                .expect("seed");
            },
            |pause| {
                update_s3_sync_settings_with(|existing| {
                    let existing = existing.cloned().expect("existing");
                    pause();
                    Ok(S3SyncSettings {
                        auto_sync: true,
                        ..existing
                    })
                })
                .expect("save");
            },
            |status| update_s3_sync_status(status).expect("status"),
            || get_s3_sync_settings().map(|s| s.status),
        );
        assert!(get_s3_sync_settings().unwrap().auto_sync, "save applied");
    }

    fn valid_s3_settings() -> S3SyncSettings {
        S3SyncSettings {
            region: "us-east-1".to_string(),
            bucket: "b".to_string(),
            access_key_id: "AKID".to_string(),
            secret_access_key: "SECRET".to_string(),
            ..S3SyncSettings::default()
        }
    }

    #[test]
    fn effective_language_prefers_stored_then_system_locale() {
        assert_eq!(effective_language_from(Some("ja"), Some("en-US")), "ja");
        assert_eq!(effective_language_from(None, Some("en-US")), "en");
        assert_eq!(effective_language_from(None, Some("ja-JP")), "ja");
        assert_eq!(effective_language_from(None, Some("zh-Hant-TW")), "zh-TW");
        assert_eq!(effective_language_from(None, None), "zh");
    }

    #[test]
    fn localized_text_uses_chinese_only_for_zh_variants() {
        assert_eq!(localized_text("en", "中", "en"), "en");
        assert_eq!(localized_text("ja", "中", "en"), "en");
        assert_eq!(localized_text("zh", "中", "en"), "中");
        assert_eq!(localized_text("zh-TW", "中", "en"), "en");
    }

    #[test]
    fn legacy_http_sync_configs_are_migrated_to_allow_insecure_http() {
        let mut settings: AppSettings = serde_json::from_value(serde_json::json!({
            "webdavSync": {
                "baseUrl": "http://192.168.1.10:5005/",
                "username": "alice",
                "password": "pw"
            },
            "s3Sync": {
                "region": "us-east-1",
                "bucket": "b",
                "accessKeyId": "AKID",
                "secretAccessKey": "SECRET",
                "endpoint": "http://192.168.1.20:9000"
            }
        }))
        .unwrap();
        settings.normalize_paths();
        let webdav = settings.webdav_sync.as_ref().unwrap();
        assert_eq!(webdav.allow_insecure_http, Some(true));
        assert!(webdav.validate().is_ok());
        let s3 = settings.s3_sync.as_ref().unwrap();
        assert_eq!(s3.allow_insecure_http, Some(true));
        assert!(s3.validate().is_ok());

        // Legacy https configs are not opted in.
        let mut settings: AppSettings = serde_json::from_value(serde_json::json!({
            "webdavSync": { "baseUrl": "https://dav.example.com/", "username": "a" }
        }))
        .unwrap();
        settings.normalize_paths();
        assert_eq!(
            settings.webdav_sync.as_ref().unwrap().allow_insecure_http,
            Some(false)
        );
    }

    #[test]
    fn sync_validate_refuses_lan_http_without_flag() {
        let webdav = WebDavSyncSettings {
            base_url: "http://192.168.1.10:5005/".to_string(),
            username: "alice".to_string(),
            allow_insecure_http: Some(false),
            ..WebDavSyncSettings::default()
        };
        assert!(webdav.validate().is_err());
        let webdav = WebDavSyncSettings {
            allow_insecure_http: Some(true),
            ..webdav
        };
        assert!(webdav.validate().is_ok());

        let mut s3 = valid_s3_settings();
        s3.endpoint = "http://minio.lan:9000".to_string();
        assert!(s3.validate().is_err());
        s3.allow_insecure_http = Some(true);
        assert!(s3.validate().is_ok());
    }

    #[test]
    fn s3_validate_rejects_control_characters() {
        assert!(valid_s3_settings().validate().is_ok());
        let mut s = valid_s3_settings();
        s.access_key_id = "AK\nID".to_string();
        assert!(s.validate().is_err());
        let mut s = valid_s3_settings();
        s.region = "us-east-1\u{0}".to_string();
        assert!(s.validate().is_err());
        let mut s = valid_s3_settings();
        s.profile = "work\t".to_string();
        assert!(s.validate().is_err());
    }

    #[test]
    fn s3_validate_rejects_dot_segments_but_allows_reserved_chars() {
        let mut s = valid_s3_settings();
        s.profile = "a+b (mac)#1".to_string();
        s.remote_root = "root?x/".to_string();
        assert!(s.validate().is_ok());
        s.profile = "../other".to_string();
        assert!(s.validate().is_err());
        let mut s = valid_s3_settings();
        s.remote_root = "a/./b".to_string();
        assert!(s.validate().is_err());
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
    fn unknown_skill_enum_values_fall_back_without_losing_other_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{
                "showInTray": false,
                "language": "ja",
                "skillSyncMethod": "hardlink-from-the-future",
                "skillStorageLocation": 42,
                "currentProviderClaude": "p1",
                "webdavSync": {"baseUrl": "https://dav.example.com", "username": "u", "password": "secret"}
            }"#,
        )
        .expect("write");

        let (settings, failure) = load_settings_from_path(&path);
        assert!(failure.is_none());
        assert_eq!(settings.skill_sync_method, SyncMethod::Auto);
        assert_eq!(
            settings.skill_storage_location,
            SkillStorageLocation::CcSwitch
        );
        assert!(!settings.show_in_tray);
        assert_eq!(settings.language.as_deref(), Some("ja"));
        assert_eq!(settings.current_provider_claude.as_deref(), Some("p1"));
        assert_eq!(
            settings.webdav_sync.as_ref().map(|s| s.password.as_str()),
            Some("secret")
        );
    }

    #[test]
    fn invalid_json_is_backed_up_and_blocks_writes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let original = r#"{"showInTray": false, "language": "#;
        fs::write(&path, original).expect("write");

        let (settings, failure) = load_settings_from_path(&path);
        let failure = failure.expect("load failure reported");
        assert!(settings.show_in_tray, "falls back to defaults in memory");

        let backup = PathBuf::from(failure.backup_path.clone().expect("backup path"));
        assert!(backup
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("settings.json.corrupt-"));
        assert_eq!(fs::read_to_string(&backup).unwrap(), original);

        write_settings_to_path(&path, &settings, Some(&failure), &mut |from, to| {
            fs::rename(from, to)
        })
        .expect_err("writes must be blocked until reset");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original,
            "original file must not be overwritten"
        );

        // After the user resets, writes go through again.
        write_settings_to_path(&path, &settings, None, &mut |from, to| fs::rename(from, to))
            .expect("write after reset");
        let (reloaded, failure) = load_settings_from_path(&path);
        assert!(failure.is_none());
        assert!(reloaded.show_in_tray);
    }

    #[test]
    fn repeated_loads_of_the_same_corrupt_file_keep_one_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"language": "#).expect("write");
        let corrupt_copies = || {
            fs::read_dir(dir.path())
                .unwrap()
                .filter(|e| {
                    e.as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with("settings.json.corrupt-")
                })
                .count()
        };

        let (_, first) = load_settings_from_path(&path);
        std::thread::sleep(std::time::Duration::from_millis(5));
        let (_, second) = load_settings_from_path(&path);
        assert_eq!(corrupt_copies(), 1);
        assert_eq!(
            first.unwrap().backup_path,
            second.unwrap().backup_path,
            "the reported backup stays the same"
        );

        // A different corrupt content is backed up separately.
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(&path, r#"{"showInTray": "#).expect("write");
        let (_, third) = load_settings_from_path(&path);
        assert_eq!(corrupt_copies(), 2);
        assert_eq!(
            fs::read_to_string(third.unwrap().backup_path.unwrap()).unwrap(),
            r#"{"showInTray": "#
        );
    }

    /// CCS-102 follow-up: a reload while settings.json is still corrupt keeps
    /// the in-memory current providers (they cannot be persisted).
    #[test]
    #[serial_test::serial]
    fn reload_with_pending_load_failure_keeps_current_providers() {
        let home = crate::test_support::TestHome::new();
        let dir = home.path().join(".cc-switch");
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("settings.json"), "{not json").expect("write");
        reload_settings().expect("reload");

        set_current_provider(&AppType::Claude, Some("p1")).expect("switch in memory");
        set_current_provider(&AppType::Codex, Some("c1")).expect("switch in memory");
        reload_settings().expect("reload again");
        assert_eq!(
            get_current_provider(&AppType::Claude).as_deref(),
            Some("p1")
        );
        assert_eq!(get_current_provider(&AppType::Codex).as_deref(), Some("c1"));

        // Once the file loads again, it is the source of truth.
        fs::remove_file(dir.join("settings.json")).expect("remove");
        reload_settings().expect("reset");
        assert_eq!(get_current_provider(&AppType::Claude), None);
    }

    #[test]
    #[serial_test::serial]
    fn reload_settings_twice_on_corrupt_file_creates_one_backup() {
        let home = crate::test_support::TestHome::new();
        let dir = home.path().join(".cc-switch");
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join("settings.json"), "{not json").expect("write");

        reload_settings().expect("reload");
        let first = get_settings_load_failure().expect("failure");
        std::thread::sleep(std::time::Duration::from_millis(5));
        reload_settings().expect("reload again");
        let second = get_settings_load_failure().expect("failure");

        let copies = fs::read_dir(&dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.corrupt-")
            })
            .count();
        assert_eq!(copies, 1);
        assert_eq!(first.backup_path, second.backup_path);

        fs::remove_file(dir.join("settings.json")).expect("remove");
        reload_settings().expect("reset");
    }

    #[test]
    fn missing_settings_file_is_not_a_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (_, failure) = load_settings_from_path(&dir.path().join("settings.json"));
        assert!(failure.is_none());
    }

    #[test]
    fn failed_write_keeps_previous_settings_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let previous = AppSettings {
            language: Some("zh".to_string()),
            ..AppSettings::default()
        };
        write_settings_to_path(&path, &previous, None, &mut |from, to| fs::rename(from, to))
            .expect("initial write");
        let before = fs::read_to_string(&path).unwrap();

        let next = AppSettings {
            language: Some("en".to_string()),
            ..AppSettings::default()
        };
        let result = write_settings_to_path(&path, &next, None, &mut |_, _| {
            Err(std::io::Error::other("injected failure"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n != "settings.json")
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
    }

    #[cfg(unix)]
    #[test]
    fn existing_world_readable_settings_file_is_tightened_to_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(&path, "{}").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");

        write_settings_to_path(&path, &AppSettings::default(), None, &mut |from, to| {
            fs::rename(from, to)
        })
        .expect("write");
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::skill::{SkillStorageLocation, SyncMethod};

/// 自定义端点配置（历史兼容，实际存储在 provider.meta.custom_endpoints）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CustomEndpoint {
    pub url: String,
    pub added_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_used: Option<i64>,
}

fn default_true() -> bool {
    true
}

/// 主页面显示的应用配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_sync_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_error_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_remote_etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub last_local_manifest_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncSettings {
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub enabled: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub auto_sync: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub base_url: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub username: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub password: String,
    #[serde(default = "default_remote_root")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub remote_root: String,
    #[serde(default = "default_profile")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub profile: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub status: WebDavSyncStatus,
    /// Accept plain `http` to a non-loopback host (CCS-914).
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub allow_insecure_http: bool,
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
            allow_insecure_http: false,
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
        crate::services::webdav::check_transport_security(&self.base_url, self.allow_insecure_http)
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct S3SyncSettings {
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub enabled: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub auto_sync: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub region: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub bucket: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub access_key_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub secret_access_key: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub endpoint: String,
    #[serde(default = "default_remote_root")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub remote_root: String,
    #[serde(default = "default_profile")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub profile: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LocalMigrations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_third_party_history_provider_bucket_v1:
        Option<CodexThirdPartyHistoryProviderBucketMigration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub codex_provider_template_v1: Option<CodexProviderTemplateMigration>,
    /// 统一会话开关的官方历史迁移标记。开关关闭时会被清除，
    /// 这样重新开启能把"关闭期间"落入 openai 桶的官方会话补迁进来。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub codex_official_history_unify_v1: Option<CodexOfficialHistoryUnifyMigration>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CodexThirdPartyHistoryProviderBucketMigration {
    pub completed_at: String,
    pub target_provider_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub source_provider_ids: Vec<String>,
    #[serde(default)]
    pub migrated_jsonl_files: usize,
    #[serde(default)]
    pub migrated_state_rows: usize,
    #[serde(default)]
    pub scanned_history_files: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CodexProviderTemplateMigration {
    pub completed_at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub migrated_provider_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
    #[cfg_attr(test, ts(optional))]
    pub codex_config_dir: Option<String>,
}

/// How a project binding takes effect (CCS-717).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ProjectBindingMode {
    /// The provider is written into the project's own config files, so
    /// sessions there use it regardless of the global provider.
    ProjectLocal,
    /// The global provider is switched when a session starts in the project.
    AutoSwitch,
}

/// A directory bound to a provider of one app (CCS-717).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProjectBinding {
    pub path: String,
    pub app: String,
    pub provider_id: String,
    pub mode: ProjectBindingMode,
    /// Keys cc-switch wrote into the project files (project-local mode), so
    /// unbinding removes exactly those.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub managed_keys: Vec<String>,
}

/// A trusted team-bundle signer (CCS-723).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TrustedBundleKey {
    pub key_id: String,
    pub public_key: String,
}

pub(crate) fn set_team_bundle_public_key(key: Option<String>) -> Result<(), AppError> {
    mutate_settings(|settings| settings.team_bundle_public_key = key)
}

pub(crate) fn set_trusted_bundle_keys(keys: Vec<TrustedBundleKey>) -> Result<(), AppError> {
    mutate_settings(|settings| settings.trusted_bundle_keys = keys)
}

/// Replaces the project bindings (CCS-717).
pub(crate) fn set_project_bindings(bindings: Vec<ProjectBinding>) -> Result<(), AppError> {
    mutate_settings(|settings| settings.project_bindings = bindings)
}

/// `settings.json` for a full export (CCS-1318): everything except the sync
/// credentials and other secrets kept in the keychain.
pub(crate) fn settings_for_export() -> AppSettings {
    let mut settings = get_settings();
    if let Some(sync) = settings.webdav_sync.as_mut() {
        sync.password.clear();
    }
    if let Some(s3) = settings.s3_sync.as_mut() {
        s3.secret_access_key.clear();
    }
    settings.webdav_backup = None;
    settings.proxy_otel_headers = None;
    settings
}

/// Applies the settings of a full export (CCS-1318). What belongs to this
/// device stays: the sync remotes and their credentials, keychain-held
/// secrets, the keychain setting, local migrations and the bundle signing
/// key (its secret half lives in this device's keychain).
pub(crate) fn restore_from_export(exported: AppSettings) -> Result<(), AppError> {
    mutate_settings(|current| {
        let mut next = exported;
        next.webdav_sync = current.webdav_sync.take();
        next.s3_sync = current.s3_sync.take();
        next.webdav_backup = current.webdav_backup.take();
        next.proxy_otel_headers = current.proxy_otel_headers.take();
        next.provider_keys_in_keychain = current.provider_keys_in_keychain;
        next.local_migrations = current.local_migrations.take();
        next.team_bundle_public_key = current.team_bundle_public_key.take();
        *current = next;
    })
}

/// 应用设置结构
///
/// 存储设备级别设置，保存在本地 `~/.cc-switch/settings.json`，不随数据库同步。
/// 这确保了云同步场景下多设备可以独立运作。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "Settings"))]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    // ===== 设备级 UI 设置 =====
    #[serde(default = "default_show_in_tray")]
    pub show_in_tray: bool,
    #[serde(default = "default_minimize_to_tray_on_close")]
    pub minimize_to_tray_on_close: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub use_app_window_controls: bool,
    /// 代理运行时主动探测已熔断的供应商（仅可达性探测，不消耗 token）
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub proxy_active_health_probe: bool,
    /// 本地代理单个请求体上限（MB），未设置时为 200 MB（CCS-402）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub proxy_max_request_body_mb: Option<u32>,
    /// Serve Prometheus metrics on `GET /metrics` of the proxy port, to
    /// loopback callers only (CCS-707).
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub proxy_metrics_enabled: bool,
    /// Export one span per proxied request and per upstream attempt over
    /// OTLP/HTTP to `proxy_otel_endpoint` (CCS-708).
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub proxy_otel_enabled: bool,
    /// OTLP/HTTP endpoint, e.g. `http://localhost:4318` (`/v1/traces` is
    /// appended unless present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub proxy_otel_endpoint: Option<String>,
    /// Include prompt content (`gen_ai.prompt`) in exported spans. Off by
    /// default: prompts never leave the machine unless this is set.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub proxy_otel_capture_content: bool,
    /// Extra OTLP request headers, `name=value` pairs separated by commas
    /// (collector authentication, CCS-913). Kept in the OS keychain when
    /// available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub proxy_otel_headers: Option<String>,
    /// 是否启用 Claude 插件联动
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub enable_claude_plugin_integration: bool,
    /// 是否跳过 Claude Code 初次安装确认
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub skip_claude_onboarding: bool,
    /// 是否开机自启
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub launch_on_startup: bool,
    /// 静默启动（程序启动时不显示主窗口，仅托盘运行）
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub silent_startup: bool,
    /// 是否在主页面启用本地代理功能（默认关闭）
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub enable_local_proxy: bool,
    /// User has confirmed the local proxy first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub proxy_confirmed: Option<bool>,
    /// User has confirmed the usage query first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub usage_confirmed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub usage_dashboard_refresh_interval_ms: Option<u32>,
    /// Whether to show the failover toggle independently on the main page
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub enable_failover_toggle: bool,
    /// Whether to show the project profile switcher on the main page header
    #[serde(default = "default_show_profile_switcher")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub show_profile_switcher: bool,
    /// Keep Codex ChatGPT login material in auth.json when switching to third-party providers.
    /// Opt-in: defaults to false so third-party switches cleanly overwrite auth.json.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub preserve_codex_official_auth_on_switch: bool,
    /// Run official Codex providers under the shared "custom" model_provider id
    /// so official sessions share one resume-history bucket with third-party
    /// providers. Opt-in: defaults to false.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub unify_codex_session_history: bool,
    /// User opted in (via the enable dialog checkbox) to migrate existing
    /// official sessions ("openai" bucket) into the shared bucket. Persisted so
    /// a failed migration retries at startup; cleared when the toggle turns off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub unify_codex_migrate_existing: Option<bool>,
    /// User has confirmed the failover toggle first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub failover_confirmed: Option<bool>,
    /// User has confirmed the first-run welcome notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub first_run_notice_confirmed: Option<bool>,
    /// User has confirmed the common config first-run notice
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub common_config_confirmed: Option<bool>,
    /// User has confirmed the WebDAV auto-sync notice (traffic warning).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub auto_sync_confirmed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub language: Option<String>,
    /// Update channel: "stable" (default) or "beta" (CCS-801).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub update_channel: Option<String>,

    // ===== 主页面显示的应用 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub visible_apps: Option<VisibleApps>,

    // ===== 设备级目录覆盖 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub claude_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub codex_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub gemini_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub grok_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub opencode_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub openclaw_config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub hermes_config_dir: Option<String>,

    // ===== 当前供应商 ID（设备级）=====
    /// 当前 Claude 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_claude: Option<String>,
    /// 当前 Claude Desktop 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_claude_desktop: Option<String>,
    /// 当前 Codex 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_codex: Option<String>,
    /// 当前 Gemini 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_gemini: Option<String>,
    /// 当前 Grok Build 供应商 ID（本地存储，优先于数据库 is_current）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_grokbuild: Option<String>,
    /// 当前 OpenCode 供应商 ID（本地存储，对 OpenCode 可能无意义，但保持结构一致）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_opencode: Option<String>,
    /// 当前 OpenClaw 供应商 ID（本地存储，对 OpenClaw 可能无意义，但保持结构一致）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_openclaw: Option<String>,
    /// 当前 Hermes 供应商 ID（本地存储，保持结构一致）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub current_provider_hermes: Option<String>,

    // ===== Skill 同步设置 =====
    /// Skill 同步方式：auto（默认，优先 symlink）、symlink、copy
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub skill_sync_method: SyncMethod,
    /// Skill 存储位置：cc_switch（默认）或 unified（~/.agents/skills/）
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub skill_storage_location: SkillStorageLocation,

    // ===== WebDAV 同步设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub webdav_sync: Option<WebDavSyncSettings>,

    // ===== S3 同步设置 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub s3_sync: Option<S3SyncSettings>,

    // ===== WebDAV 备份设置（旧版，保留向后兼容）=====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub webdav_backup: Option<serde_json::Value>,

    // ===== 备份策略设置 =====
    /// Auto-backup interval in hours (default 24, 0 = disabled)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub backup_interval_hours: Option<u32>,
    /// Maximum number of backup files to retain (default 10)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub backup_retain_count: Option<u32>,
    /// Upload an encrypted copy of each scheduled backup to the sync remote
    /// (WebDAV, else S3; CCS-721). Default off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub backup_remote_upload: Option<bool>,

    // ===== Configuration lifecycle (CCS-715/716) =====
    /// When the switch dialog shows a preview of the files a switch writes:
    /// "always" | "firstSwitch" | "never" (default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub switch_preview_mode: Option<String>,
    /// Number of switch-history entries kept (default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub switch_history_retain: Option<u32>,
    /// Directories bound to a provider (CCS-717).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub project_bindings: Vec<ProjectBinding>,
    /// Periodic MCP health checks every N minutes (CCS-720); unset/0 = off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub mcp_health_check_interval_minutes: Option<u32>,
    /// Public half of this device's team-bundle signing key (CCS-723).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub team_bundle_public_key: Option<String>,
    /// Signers whose team bundles are trusted (CCS-723).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub trusted_bundle_keys: Vec<TrustedBundleKey>,

    // ===== 终端设置 =====
    /// 首选终端应用（可选，默认使用系统默认终端）
    /// - macOS: "terminal" | "iterm2" | "warp" | "alacritty" | "kitty" | "ghostty" | "wezterm" | "kaku"
    /// - Windows: "cmd" | "powershell" | "wt" (Windows Terminal)
    /// - Linux: "gnome-terminal" | "konsole" | "xfce4-terminal" | "alacritty" | "kitty" | "ghostty"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub preferred_terminal: Option<String>,

    // ===== 本机自动迁移状态 =====
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub local_migrations: Option<LocalMigrations>,

    // ===== 模型定价远程更新（CCS-310）=====
    /// Daily signed pricing update check; `Some(false)` opts out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub pricing_auto_update: Option<bool>,
    /// seedVersion of the last applied remote pricing file (backend-owned).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub remote_pricing_seed_version: Option<u32>,

    // ===== 供应商密钥存储（CCS-304）=====
    /// Store provider API keys in the OS keychain (`keyring:` references in
    /// the database). Changed only through `set_provider_key_storage`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub provider_keys_in_keychain: bool,

    // ===== 会话管理 =====
    /// Session manager preferences (resume templates, data dir overrides,
    /// transcript masking). Managed through dedicated commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub session_manager: Option<SessionManagerSettings>,

    // ===== 桌面通知（CCS-727）=====
    /// Per-event desktop notification switches; absent events are on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub notifications: Option<NotificationSettings>,

    // ===== 迷你切换器（CCS-729）=====
    /// Global hotkey (Tauri accelerator) that toggles the mini switcher
    /// window; `None` = off. Changed only through `set_mini_switcher_hotkey`,
    /// which checks conflicts and registers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub mini_switcher_hotkey: Option<String>,
}

/// Desktop notification switches per event (CCS-727). The frontend's
/// notification service reads them; `None` means the event is enabled.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub failover_switch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub breaker_open: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub quota_near_limit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sync_conflict: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub update_available: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub switch_failed: Option<bool>,
    /// A spend budget crossed 80 % / 100 % (CCS-701).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub budget_alert: Option<bool>,
    /// A provider's balance fell below its routing threshold (CCS-1307).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub low_balance: Option<bool>,
}

/// Session manager preferences (CCS-306).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionManagerSettings {
    /// provider id → resume command template with `{session_id}` / `{cwd}`
    /// placeholders (substituted and escaped by the backend).
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub resume_templates: std::collections::HashMap<String, String>,
    /// provider id → data directory overriding the CLI's default location.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub data_dirs: std::collections::HashMap<String, String>,
    /// Mask API keys / bearer tokens in the transcript view.
    #[serde(default = "default_true_flag")]
    pub mask_secrets: bool,
    /// Size cap of the session trash in MiB (CCS-915); the oldest entries
    /// are purged beyond it. Default 1024.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub session_trash_max_mb: Option<u32>,
}

fn default_true_flag() -> bool {
    true
}

impl Default for SessionManagerSettings {
    fn default() -> Self {
        Self {
            resume_templates: Default::default(),
            data_dirs: Default::default(),
            mask_secrets: true,
            session_trash_max_mb: None,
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
            proxy_active_health_probe: false,
            proxy_max_request_body_mb: None,
            proxy_metrics_enabled: false,
            proxy_otel_enabled: false,
            proxy_otel_endpoint: None,
            proxy_otel_capture_content: false,
            proxy_otel_headers: None,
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
            auto_sync_confirmed: None,
            language: None,
            update_channel: None,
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
            switch_preview_mode: None,
            switch_history_retain: None,
            project_bindings: Vec::new(),
            mcp_health_check_interval_minutes: None,
            team_bundle_public_key: None,
            trusted_bundle_keys: Vec::new(),
            backup_remote_upload: None,
            preferred_terminal: None,
            local_migrations: None,
            session_manager: None,
            notifications: None,
            mini_switcher_hotkey: None,
            pricing_auto_update: None,
            remote_pricing_seed_version: None,
            provider_keys_in_keychain: false,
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
            .filter(|s| is_language_tag(s))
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
        if let Ok(content) = fs::read_to_string(&path) {
            match serde_json::from_str::<AppSettings>(&content) {
                Ok(mut settings) => {
                    settings.normalize_paths();
                    let had_plaintext_secrets = has_plaintext_sync_secrets(&settings);
                    restore_sync_secrets_from_keychain(&mut settings);
                    if had_plaintext_secrets && crate::auth::keychain_available() {
                        // One-time migration: move plaintext sync secrets into the keychain.
                        if let Err(e) = save_settings_file(&settings) {
                            log::warn!("迁移同步凭据到系统钥匙串失败: {e}");
                        }
                    }
                    settings
                }
                Err(err) => {
                    // 不要静默覆盖：先把损坏文件改名保留，再使用默认设置，并通知前端。
                    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
                    let corrupt = path.with_file_name(format!("settings.json.corrupt-{ts}"));
                    let preserved = fs::rename(&path, &corrupt).is_ok();
                    log::error!(
                        "解析设置文件失败，已使用默认设置。路径: {}, 错误: {}, 原文件{}",
                        path.display(),
                        err,
                        if preserved {
                            format!("已保留为 {}", corrupt.display())
                        } else {
                            "保留失败".to_string()
                        }
                    );
                    crate::init_status::set_settings_recovery(
                        crate::init_status::SettingsRecoveryPayload {
                            error: err.to_string(),
                            preserved_path: preserved
                                .then(|| corrupt.to_string_lossy().to_string()),
                        },
                    );
                    Self::default()
                }
            }
        } else {
            Self::default()
        }
    }
}

const WEBDAV_PASSWORD_ACCOUNT: &str = "webdav-password";
const S3_SECRET_ACCOUNT: &str = "s3-secret-access-key";
const OTEL_HEADERS_ACCOUNT: &str = "otel-headers";

fn sync_secret_store(account: &str) -> crate::auth::keychain::KeychainTokenStore {
    crate::auth::keychain::KeychainTokenStore::new(account)
}

fn has_plaintext_sync_secrets(settings: &AppSettings) -> bool {
    settings
        .webdav_sync
        .as_ref()
        .is_some_and(|s| !s.password.is_empty())
        || settings
            .s3_sync
            .as_ref()
            .is_some_and(|s| !s.secret_access_key.is_empty())
        || settings
            .proxy_otel_headers
            .as_deref()
            .is_some_and(|h| !h.is_empty())
}

/// Move one secret into the keychain. Returns the value to persist in
/// `settings.json`: empty when the keychain holds it, the plaintext otherwise
/// (keychain unavailable or write failed).
fn stash_secret(account: &str, secret: &str) -> String {
    use crate::auth::SecureTokenStore;
    if !crate::auth::keychain_available() {
        return secret.to_string();
    }
    let store = sync_secret_store(account);
    if secret.is_empty() {
        if let Err(e) = store.delete() {
            log::warn!("删除钥匙串中的 {account} 失败: {e}");
        }
        return String::new();
    }
    match store.save(secret) {
        Ok(()) => String::new(),
        Err(e) => {
            log::warn!("写入系统钥匙串失败，{account} 将保存在 settings.json (0600): {e}");
            secret.to_string()
        }
    }
}

fn restore_secret(account: &str) -> Option<String> {
    use crate::auth::SecureTokenStore;
    if !crate::auth::keychain_available() {
        return None;
    }
    match sync_secret_store(account).load() {
        Ok(value) => value,
        Err(e) => {
            log::warn!("读取钥匙串中的 {account} 失败: {e}");
            None
        }
    }
}

/// Fill sync secrets that are kept in the OS keychain (CCS-304).
fn restore_sync_secrets_from_keychain(settings: &mut AppSettings) {
    if let Some(sync) = settings.webdav_sync.as_mut() {
        if sync.password.is_empty() {
            if let Some(secret) = restore_secret(WEBDAV_PASSWORD_ACCOUNT) {
                sync.password = secret;
            }
        }
    }
    if let Some(s3) = settings.s3_sync.as_mut() {
        if s3.secret_access_key.is_empty() {
            if let Some(secret) = restore_secret(S3_SECRET_ACCOUNT) {
                s3.secret_access_key = secret;
            }
        }
    }
    // CCS-913: OTLP collector headers; an empty placeholder marks them as
    // kept in the keychain.
    if settings.proxy_otel_headers.as_deref() == Some("") {
        settings.proxy_otel_headers = restore_secret(OTEL_HEADERS_ACCOUNT);
    }
}

fn save_settings_file(settings: &AppSettings) -> Result<(), AppError> {
    let mut normalized = settings.clone();
    normalized.normalize_paths();
    // WebDAV password / S3 secret go to the OS keychain when available;
    // settings.json then only keeps an empty placeholder.
    if let Some(sync) = normalized.webdav_sync.as_mut() {
        sync.password = stash_secret(WEBDAV_PASSWORD_ACCOUNT, &sync.password);
    }
    if let Some(s3) = normalized.s3_sync.as_mut() {
        s3.secret_access_key = stash_secret(S3_SECRET_ACCOUNT, &s3.secret_access_key);
    }
    if let Some(headers) = normalized.proxy_otel_headers.as_mut() {
        *headers = stash_secret(OTEL_HEADERS_ACCOUNT, headers);
    }
    let Some(path) = AppSettings::settings_path() else {
        return Err(AppError::Config("无法获取用户主目录".to_string()));
    };

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    // 原子写入 + 0600：崩溃不会留下半写文件，且同步凭据不会被其他用户读取。
    crate::config::atomic_write_with_mode(&path, json.as_bytes(), 0o600)?;
    remember_file_stamp();

    Ok(())
}

static SETTINGS_STORE: OnceLock<RwLock<AppSettings>> = OnceLock::new();

fn settings_store() -> &'static RwLock<AppSettings> {
    SETTINGS_STORE.get_or_init(|| RwLock::new(load_and_remember()))
}

/// `settings.json` (path, mtime and length) as this process last read or
/// wrote it (CCS-1022).
type FileStamp = (PathBuf, Option<(std::time::SystemTime, u64)>);
static FILE_STAMP: std::sync::Mutex<Option<FileStamp>> = std::sync::Mutex::new(None);

fn file_state(path: &std::path::Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn remember_file_stamp() {
    if let Some(path) = AppSettings::settings_path() {
        let state = file_state(&path);
        *FILE_STAMP.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, state));
    }
}

fn load_and_remember() -> AppSettings {
    let settings = AppSettings::load_from_file();
    remember_file_stamp();
    settings
}

/// Whether another process (`cc-switch --direct`, an older CLI) changed
/// `settings.json` since this process read or wrote it.
fn changed_on_disk() -> bool {
    let Some(path) = AppSettings::settings_path() else {
        return false;
    };
    let Some(now) = file_state(&path) else {
        return false;
    };
    match &*FILE_STAMP.lock().unwrap_or_else(|e| e.into_inner()) {
        Some((stamped, before)) if *stamped == path => *before != Some(now),
        _ => false,
    }
}

/// Reloads the cached settings before a mutation when the file changed
/// underneath, so a stale in-memory copy never overwrites another
/// process's change (CCS-1022).
fn refresh_if_changed_on_disk(current: &mut AppSettings) {
    if changed_on_disk() {
        log::info!("settings.json changed on disk; reloading before the update");
        *current = load_and_remember();
    }
}

/// Bumped on every settings write, so derived values can be cached
/// (CCS-1107: the proxy's OTel export config).
static SETTINGS_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The settings generation; changes whenever the settings may have changed.
pub fn settings_generation() -> u64 {
    SETTINGS_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

fn settings_store_write() -> std::sync::LockResult<std::sync::RwLockWriteGuard<'static, AppSettings>>
{
    let guard = settings_store().write();
    SETTINGS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    guard
}

pub(crate) fn resolve_override_path(raw: &str) -> PathBuf {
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

pub fn update_settings(mut new_settings: AppSettings) -> Result<(), AppError> {
    new_settings.normalize_paths();
    save_settings_file(&new_settings)?;

    let mut guard = settings_store_write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    *guard = new_settings;
    Ok(())
}

/// Apply a key-level patch (camelCase keys, as the frontend sends them) to
/// the current settings while holding the settings lock (CCS-528). Keys that
/// are not in the patch keep their current value, so a writer holding a stale
/// snapshot can no longer revert changes made meanwhile by the tray, another
/// view or the backend. `guard` runs on the merged value before it is saved
/// (used to keep backend-managed fields and secrets intact).
pub fn patch_settings<G>(
    patch: &serde_json::Map<String, serde_json::Value>,
    guard: G,
) -> Result<AppSettings, AppError>
where
    G: FnOnce(AppSettings, &AppSettings) -> AppSettings,
{
    let mut lock = settings_store_write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    refresh_if_changed_on_disk(&mut lock);
    let current = lock.clone();
    let mut value =
        serde_json::to_value(&current).map_err(|e| AppError::JsonSerialize { source: e })?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| AppError::Config("settings are not a JSON object".to_string()))?;
    for (key, patch_value) in patch {
        object.insert(key.clone(), patch_value.clone());
    }
    let merged: AppSettings = serde_json::from_value(value)
        .map_err(|e| AppError::InvalidInput(format!("invalid settings patch: {e}")))?;
    let mut next = guard(merged, &current);
    next.normalize_paths();
    save_settings_file(&next)?;
    *lock = next.clone();
    Ok(next)
}

fn mutate_settings<F>(mutator: F) -> Result<(), AppError>
where
    F: FnOnce(&mut AppSettings),
{
    // A switch preview (CCS-716) must not change device settings.
    if crate::dry_run::active() {
        return Ok(());
    }
    let mut guard = settings_store_write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    refresh_if_changed_on_disk(&mut guard);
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
    let fresh_settings = load_and_remember();
    let mut guard = settings_store_write().unwrap_or_else(|e| {
        log::warn!("设置锁已毒化，使用恢复值: {e}");
        e.into_inner()
    });
    *guard = fresh_settings;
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

/// Persist the "provider keys in keychain" preference (CCS-304).
pub fn set_provider_keys_in_keychain(enabled: bool) -> Result<(), AppError> {
    mutate_settings(|s| {
        s.provider_keys_in_keychain = enabled;
    })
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

/// Record the applied remote pricing version (CCS-310).
pub fn set_remote_pricing_seed_version(version: u32) -> Result<(), AppError> {
    mutate_settings(|settings| settings.remote_pricing_seed_version = Some(version))
}

// ===== 会话管理设置 =====

/// Current session manager preferences (defaults when unset).
pub fn get_session_manager_settings() -> SessionManagerSettings {
    settings_store()
        .read()
        .unwrap_or_else(|e| {
            log::warn!("设置锁已毒化，使用恢复值: {e}");
            e.into_inner()
        })
        .session_manager
        .clone()
        .unwrap_or_default()
}

/// Persist session manager preferences (caller validates the content).
pub fn set_session_manager_settings(value: SessionManagerSettings) -> Result<(), AppError> {
    mutate_settings(|settings| {
        settings.session_manager = if value == SessionManagerSettings::default() {
            None
        } else {
            Some(value)
        };
    })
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

/// UI languages are the locale files of the frontend (CCS-734), so any
/// well-formed BCP 47 style tag (`de`, `zh-TW`, `pt-BR`) is kept.
fn is_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    (2..=3).contains(&primary.len())
        && primary.chars().all(|c| c.is_ascii_lowercase())
        && tag.len() <= 35
        && parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;

    #[test]
    fn auto_sync_confirmed_is_optional_in_old_settings_files() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(settings.auto_sync_confirmed, None);
        let json = serde_json::to_value(&settings).unwrap();
        assert!(json.get("autoSyncConfirmed").is_none());
    }

    /// The WebDAV auto-sync confirmation is saved through `patch_settings`
    /// (and `save_settings`); it used to be dropped because the field was
    /// missing here, so the notice came back on every launch.
    #[test]
    #[serial_test::serial]
    fn auto_sync_confirmed_persists_to_the_settings_file() {
        let home = tempfile::tempdir().unwrap();
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let previous = get_settings();

        let mut patch = serde_json::Map::new();
        patch.insert("autoSyncConfirmed".into(), serde_json::json!(true));
        let saved = patch_settings(&patch, |merged, _| merged).unwrap();
        assert_eq!(saved.auto_sync_confirmed, Some(true));
        assert_eq!(get_settings().auto_sync_confirmed, Some(true));
        let on_disk = AppSettings::load_from_file();
        assert_eq!(on_disk.auto_sync_confirmed, Some(true));

        *settings_store().write().unwrap() = previous;
        match old_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn language_accepts_any_locale_tag_and_drops_garbage() {
        for tag in ["en", "zh", "zh-TW", "ja", "de", "pt-BR"] {
            assert!(is_language_tag(tag), "{tag}");
        }
        for tag in [
            "",
            "EN",
            "d",
            "../etc",
            "de_DE",
            "zh-",
            "a-very-long-language-tag-x",
        ] {
            assert!(!is_language_tag(tag), "{tag}");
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

    #[test]
    fn notification_settings_round_trip_camel_case() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({
            "notifications": { "breakerOpen": false, "updateAvailable": true }
        }))
        .expect("settings");
        let notifications = settings.notifications.clone().expect("notifications");
        assert_eq!(notifications.breaker_open, Some(false));
        assert_eq!(notifications.update_available, Some(true));
        assert_eq!(notifications.failover_switch, None);

        let value = serde_json::to_value(&settings).expect("serialize");
        assert_eq!(
            value["notifications"],
            serde_json::json!({ "breakerOpen": false, "updateAvailable": true })
        );
        assert!(serde_json::to_value(AppSettings::default())
            .expect("serialize")
            .get("notifications")
            .is_none());
    }

    #[test]
    fn notification_settings_budget_alert_is_optional() {
        // Settings written before the budget switch existed still load, and
        // leave it unset (= on).
        let old: NotificationSettings =
            serde_json::from_value(serde_json::json!({ "breakerOpen": false }))
                .expect("old settings");
        assert_eq!(old.budget_alert, None);

        let off: NotificationSettings =
            serde_json::from_value(serde_json::json!({ "budgetAlert": false }))
                .expect("budget alert off");
        assert_eq!(off.budget_alert, Some(false));
        assert_eq!(
            serde_json::to_value(&off).expect("serialize"),
            serde_json::json!({ "budgetAlert": false })
        );
    }
}

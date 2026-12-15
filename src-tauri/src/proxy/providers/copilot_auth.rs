//! GitHub Copilot Authentication Module
//!
//! 实现 GitHub OAuth 设备码流程和 Copilot 令牌管理。
//! 支持多账号认证，每个 Provider 可关联不同的 GitHub 账号。
//!
//! ## 认证流程
//! 1. 启动设备码流程，获取 device_code 和 user_code
//! 2. 用户在浏览器中完成 GitHub 授权
//! 3. 轮询获取 access_token
//! 4. 使用 GitHub token 获取 Copilot token
//! 5. 自动刷新 Copilot token（到期前 60 秒）
//!
//! ## 多账号支持 (v3)
//! - 每个 GitHub 账号独立存储 token
//! - Provider 通过 meta.authBinding 关联账号
//! - 自动迁移 v1 单账号格式到 v3 多账号 + 默认账号格式

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

/// GitHub OAuth 客户端 ID（VS Code）- 用于 github.com
const GITHUB_CLIENT_ID: &str = "Iv1.b507a08c87ecfe98";

/// GitHub OAuth 客户端 ID（与 OpenCode 相同）- 在所有 GHES Copilot 实例上预注册
const GITHUB_CLIENT_ID_GHES: &str = "Ov23li8tweQw6odWQebz";

/// 默认 GitHub 域名
const DEFAULT_GITHUB_DOMAIN: &str = "github.com";

/// 根据域名选择 OAuth 客户端 ID
fn github_client_id(domain: &str) -> &'static str {
    if domain == DEFAULT_GITHUB_DOMAIN {
        GITHUB_CLIENT_ID
    } else {
        GITHUB_CLIENT_ID_GHES
    }
}

fn default_github_domain() -> String {
    DEFAULT_GITHUB_DOMAIN.to_string()
}

/// GitHub 设备码 URL
fn github_device_code_url(domain: &str) -> String {
    format!("https://{domain}/login/device/code")
}

/// GitHub OAuth Token URL
fn github_oauth_token_url(domain: &str) -> String {
    format!("https://{domain}/login/oauth/access_token")
}

/// GitHub API 基础 URL（github.com 用 api.github.com，GHES 用 {domain}/api/v3）
fn github_api_base(domain: &str) -> String {
    if domain == DEFAULT_GITHUB_DOMAIN {
        "https://api.github.com".to_string()
    } else {
        format!("https://{domain}/api/v3")
    }
}

/// Copilot Token URL
fn copilot_token_url(domain: &str) -> String {
    format!("{}/copilot_internal/v2/token", github_api_base(domain))
}

/// GitHub User API URL
fn github_user_url(domain: &str) -> String {
    format!("{}/user", github_api_base(domain))
}

/// Copilot 使用量 API URL
fn copilot_usage_url(domain: &str) -> String {
    format!("{}/copilot_internal/user", github_api_base(domain))
}

/// Copilot API 基础地址（github.com 用 api.githubcopilot.com，GHES 用 copilot-api.{domain}）
fn copilot_api_base(domain: &str) -> String {
    if domain == DEFAULT_GITHUB_DOMAIN {
        "https://api.githubcopilot.com".to_string()
    } else {
        format!("https://copilot-api.{domain}")
    }
}

/// Token 刷新提前量（秒）
const TOKEN_REFRESH_BUFFER_SECONDS: i64 = 60;

/// How long a fetched Copilot `/models` list is reused before it is fetched
/// again (PROV-41: it used to live for the whole process, although the
/// forwarder documents a 5-minute cache).
const COPILOT_MODELS_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// A cached Copilot `/models` list and when it was fetched.
#[derive(Debug, Clone)]
struct CachedCopilotModels {
    fetched_at: std::time::Instant,
    models: Vec<CopilotModel>,
}

impl CachedCopilotModels {
    fn new(models: Vec<CopilotModel>) -> Self {
        Self {
            fetched_at: std::time::Instant::now(),
            models,
        }
    }

    fn is_fresh(&self) -> bool {
        self.fetched_at.elapsed() < COPILOT_MODELS_CACHE_TTL
    }
}

/// Map a device-flow `error` from the OAuth token endpoint.
fn device_flow_error(
    error: &str,
    interval: Option<u64>,
    description: Option<String>,
) -> CopilotAuthError {
    match error {
        "authorization_pending" => CopilotAuthError::AuthorizationPending,
        // RFC 8628: keep polling, at the interval GitHub sent (or 5 s slower
        // when it sent none); CCS-077.
        "slow_down" => CopilotAuthError::SlowDown(interval.unwrap_or(0)),
        "expired_token" => CopilotAuthError::ExpiredToken,
        "access_denied" => CopilotAuthError::AccessDenied,
        _ => CopilotAuthError::NetworkError(format!(
            "{}: {}",
            error,
            description.unwrap_or_default()
        )),
    }
}

/// 判断是否为 GitHub Enterprise Server（非 github.com）
fn is_ghes(domain: &str) -> bool {
    domain != DEFAULT_GITHUB_DOMAIN
}

/// Whether an upstream Copilot error is a 400 `model_not_supported` (the
/// error code appears in the JSON body as `error.code`).
fn is_model_not_supported_error(status: u16, body: Option<&str>) -> bool {
    status == 400 && body.is_some_and(|b| b.contains("model_not_supported"))
}

/// 归一化 GitHub 域名（SSOT）：
/// - 小写化
/// - 剥离协议（https:// http://）
/// - 剥离尾斜杠、path、query、fragment
/// - 拒绝包含 userinfo（@）的输入
/// - 保留端口号（如有）
fn normalize_github_domain(raw: &str) -> Result<String, CopilotAuthError> {
    let s = raw.trim();
    // 剥离协议
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    // 取 host 部分（到第一个 / 或 ? 或 #）
    let host = s.split(&['/', '?', '#'][..]).next().unwrap_or(s);
    // 拒绝 userinfo
    if host.contains('@') {
        return Err(CopilotAuthError::InvalidDomain(raw.to_string()));
    }
    let normalized = host.to_lowercase();
    if normalized.is_empty() {
        return Err(CopilotAuthError::InvalidDomain(raw.to_string()));
    }
    Ok(normalized)
}

/// 生成复合账号 ID，确保不同 GHES 实例的 user ID 不会冲突。
/// github.com 账号保持原格式（向后兼容），GHES 账号使用 `domain:user_id` 格式。
fn composite_account_id(domain: &str, user_id: u64) -> String {
    if domain == DEFAULT_GITHUB_DOMAIN {
        user_id.to_string()
    } else {
        format!("{}:{}", domain, user_id)
    }
}

/// Copilot API Header 常量
pub const COPILOT_EDITOR_VERSION: &str = "vscode/1.110.1";
pub const COPILOT_PLUGIN_VERSION: &str = "copilot-chat/0.38.2";
pub const COPILOT_USER_AGENT: &str = "GitHubCopilotChat/0.38.2";
pub const COPILOT_API_VERSION: &str = "2025-10-01";
pub const COPILOT_INTEGRATION_ID: &str = "vscode-chat";

/// Copilot 使用量响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotUsageResponse {
    /// Copilot 计划类型
    pub copilot_plan: String,
    /// 配额重置日期
    pub quota_reset_date: String,
    /// 配额快照
    pub quota_snapshots: QuotaSnapshots,
    /// API 端点信息 (用于动态获取 API URL)
    #[serde(default)]
    pub endpoints: Option<CopilotEndpoints>,
}

/// Copilot API 端点信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotEndpoints {
    /// API 端点 URL
    pub api: String,
    /// Telemetry 端点 URL
    #[serde(default)]
    pub telemetry: Option<String>,
}

/// 配额快照
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaSnapshots {
    /// Chat 配额
    pub chat: QuotaDetail,
    /// Completions 配额
    pub completions: QuotaDetail,
    /// Premium 交互配额
    pub premium_interactions: QuotaDetail,
}

/// 配额详情
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaDetail {
    /// 总配额
    pub entitlement: i64,
    /// 剩余配额
    pub remaining: i64,
    /// 剩余百分比
    pub percent_remaining: f64,
    /// 是否无限
    pub unlimited: bool,
}

/// Copilot 可用模型
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotModel {
    /// 模型 ID（用于 API 调用）
    pub id: String,
    /// 模型显示名称
    pub name: String,
    /// 模型供应商
    pub vendor: String,
    /// 是否在模型选择器中显示
    pub model_picker_enabled: bool,
}

/// Copilot Models API 响应
#[derive(Debug, Deserialize)]
struct CopilotModelsResponse {
    data: Vec<CopilotModelsResponseItem>,
}

/// Copilot Models API 响应项
#[derive(Debug, Deserialize)]
struct CopilotModelsResponseItem {
    id: String,
    name: String,
    vendor: String,
    model_picker_enabled: bool,
}

/// Copilot 认证错误
#[derive(Debug, thiserror::Error)]
pub enum CopilotAuthError {
    #[error("设备码流程未启动")]
    DeviceFlowNotStarted,

    #[error("等待用户授权中")]
    AuthorizationPending,

    /// GitHub asked the device flow to poll more slowly; carries the new
    /// interval in seconds (CCS-077). The text is matched by the frontend.
    #[error("slow_down (interval={0})")]
    SlowDown(u64),

    #[error("用户拒绝授权")]
    AccessDenied,

    #[error("设备码已过期")]
    ExpiredToken,

    #[error("GitHub 令牌无效或已过期")]
    GitHubTokenInvalid,

    #[error("Copilot 令牌获取失败: {0}")]
    CopilotTokenFetchFailed(String),

    #[error("网络错误: {0}")]
    NetworkError(String),

    #[error("解析错误: {0}")]
    ParseError(String),

    #[error("IO 错误: {0}")]
    IoError(String),

    #[error("用户未订阅 Copilot")]
    NoCopilotSubscription,

    #[error("账号不存在: {0}")]
    AccountNotFound(String),

    #[error("无效的 GitHub 域名: {0}")]
    InvalidDomain(String),
}

impl From<reqwest::Error> for CopilotAuthError {
    fn from(err: reqwest::Error) -> Self {
        CopilotAuthError::NetworkError(err.to_string())
    }
}

impl From<std::io::Error> for CopilotAuthError {
    fn from(err: std::io::Error) -> Self {
        CopilotAuthError::IoError(err.to_string())
    }
}

/// GitHub 设备码响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubDeviceCodeResponse {
    /// 设备码（用于轮询）
    pub device_code: String,
    /// 用户码（显示给用户）
    pub user_code: String,
    /// 验证 URL
    pub verification_uri: String,
    /// 过期时间（秒）
    pub expires_in: u64,
    /// 轮询间隔（秒）
    pub interval: u64,
}

/// GitHub OAuth Token 响应
#[derive(Clone, Serialize, Deserialize)]
struct GitHubOAuthResponse {
    access_token: Option<String>,
    token_type: Option<String>,
    scope: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
    /// New minimum polling interval sent with `slow_down`.
    interval: Option<u64>,
}

crate::secrets::debug_redacted!(GitHubOAuthResponse { token_type, scope, error, error_description, interval } secret { access_token });

/// Copilot Token
#[derive(Clone, Serialize, Deserialize)]
pub struct CopilotToken {
    /// JWT Token
    pub token: String,
    /// 过期时间戳（Unix 秒）
    pub expires_at: i64,
}

crate::secrets::debug_redacted!(CopilotToken { expires_at } secret { token });

impl CopilotToken {
    /// 检查令牌是否即将过期（提前 60 秒）
    pub fn is_expiring_soon(&self) -> bool {
        let now = chrono::Utc::now().timestamp();
        self.expires_at - now < TOKEN_REFRESH_BUFFER_SECONDS
    }

    /// The token has actually expired (no refresh buffer).
    pub fn is_expired(&self) -> bool {
        chrono::Utc::now().timestamp() >= self.expires_at
    }
}

/// Per-request timeout for token refresh calls (PERF-44): the global client
/// allows 600 s, which would park every request of the account behind a
/// blackholed auth endpoint.
pub(crate) const TOKEN_REFRESH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Per-request timeout for the other control-plane calls (device flow,
/// user, models, usage, endpoint; CCS-077 / B4-06).
pub(crate) const CONTROL_PLANE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// After a transient (network, 5xx) token refresh failure, waiters and later
/// requests do not retry the refresh for this long; they use the cached
/// token while it is still valid, or fail fast (CCS-077 / P3-10).
pub(crate) const TRANSIENT_REFRESH_BACKOFF: std::time::Duration =
    std::time::Duration::from_secs(30);
/// Copilot Token API 响应
#[derive(Deserialize)]
struct CopilotTokenResponse {
    token: String,
    expires_at: i64,
    #[allow(dead_code)]
    refresh_in: Option<i64>,
}

crate::secrets::debug_redacted!(CopilotTokenResponse { expires_at, refresh_in } secret { token });

/// GitHub 用户信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubUser {
    pub login: String,
    pub id: u64,
    pub avatar_url: Option<String>,
}

/// GitHub 账号（公开信息，返回给前端）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubAccount {
    /// GitHub 用户 ID（字符串形式，作为唯一标识）
    pub id: String,
    /// GitHub 用户名
    pub login: String,
    /// 头像 URL
    pub avatar_url: Option<String>,
    /// 认证时间戳
    pub authenticated_at: i64,
    /// GitHub 域名（github.com 或 GHES 域名）
    #[serde(default = "default_github_domain")]
    pub github_domain: String,
    /// 托管账号是否需要重新登录以补全缺失的凭据。
    /// Codex：缺少持久化 id_token 的旧账号为 true；Copilot 恒为 false。
    #[serde(default)]
    pub reauth_required: bool,
}

impl From<&GitHubAccountData> for GitHubAccount {
    fn from(data: &GitHubAccountData) -> Self {
        GitHubAccount {
            id: composite_account_id(&data.github_domain, data.user.id),
            login: data.user.login.clone(),
            avatar_url: data.user.avatar_url.clone(),
            authenticated_at: data.authenticated_at,
            github_domain: data.github_domain.clone(),
            reauth_required: false,
        }
    }
}

/// Copilot 认证状态（支持多账号）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotAuthStatus {
    /// 所有已认证的账号
    pub accounts: Vec<GitHubAccount>,
    /// 默认账号 ID（显式状态，避免依赖 HashMap 顺序）
    pub default_account_id: Option<String>,
    /// 旧认证数据迁移失败时的状态消息（用于前端提示）
    pub migration_error: Option<String>,
    /// 是否已认证（向后兼容：有任意账号即为 true）
    pub authenticated: bool,
    /// GitHub 用户名（向后兼容：第一个账号的用户名）
    pub username: Option<String>,
    /// Copilot 令牌过期时间（向后兼容：第一个账号的过期时间）
    pub expires_at: Option<i64>,
}

/// 账号数据（内部存储结构）
#[derive(Clone, Serialize, Deserialize)]
struct GitHubAccountData {
    /// GitHub OAuth Token
    ///
    /// Kept in the OS keychain (CCS-038): the JSON file holds an empty string
    /// and `token_in_keychain: true`. Only when no keychain is available is
    /// the token written to the file (0600 on Unix), with a warning.
    #[serde(default)]
    pub github_token: String,
    /// `github_token` lives in the keychain (CCS-038).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub token_in_keychain: bool,
    /// 用户信息
    pub user: GitHubUser,
    /// 认证时间戳
    pub authenticated_at: i64,
    /// GitHub 域名（github.com 或 GHES 域名）
    #[serde(default = "default_github_domain")]
    pub github_domain: String,
}

crate::secrets::debug_redacted!(GitHubAccountData { user, authenticated_at, github_domain, token_in_keychain } secret { github_token });

/// 持久化存储结构（v3 多账号 + 默认账号格式）
#[derive(Clone, Serialize, Deserialize, Default)]
struct CopilotAuthStore {
    /// 存储格式版本（3 = 多账号 + 默认账号格式）
    #[serde(default)]
    version: u32,
    /// 多账号数据（key = GitHub user ID）
    #[serde(default)]
    accounts: HashMap<String, GitHubAccountData>,
    /// 默认账号 ID
    #[serde(skip_serializing_if = "Option::is_none")]
    default_account_id: Option<String>,
    /// 兼容 v1 单账号格式的字段
    #[serde(skip_serializing_if = "Option::is_none")]
    github_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    authenticated_at: Option<i64>,
    /// Keychain namespace of this file's tokens (CCS-038).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keychain_namespace: Option<String>,
}

crate::secrets::debug_redacted!(CopilotAuthStore { version, accounts, default_account_id, authenticated_at, keychain_namespace } secret { github_token });

/// Copilot 认证管理器（支持多账号）
pub struct CopilotAuthManager {
    /// 所有 GitHub 账号（key = GitHub user ID）
    accounts: Arc<RwLock<HashMap<String, GitHubAccountData>>>,
    /// 默认账号 ID
    default_account_id: Arc<RwLock<Option<String>>>,
    /// 每个账号的刷新锁，避免并发刷新重复打 GitHub API
    refresh_locks: Arc<RwLock<HashMap<String, Arc<Mutex<()>>>>>,
    /// Copilot Token 缓存（key = GitHub user ID，内存缓存，自动刷新）
    copilot_tokens: Arc<RwLock<HashMap<String, CopilotToken>>>,
    /// Copilot Models 缓存（key = GitHub user ID，仅进程内复用）
    copilot_models: Arc<RwLock<HashMap<String, CachedCopilotModels>>>,
    /// Copilot API 端点缓存（key = GitHub user ID，从 /copilot_internal/user 获取）
    api_endpoints: Arc<RwLock<HashMap<String, String>>>,
    /// 每个账号的端点拉取锁，避免并发拉取重复打 GitHub API
    endpoint_locks: Arc<RwLock<HashMap<String, Arc<Mutex<()>>>>>,
    /// 存储路径
    storage_path: PathBuf,
    /// 待迁移的旧格式 token
    pending_migration: Arc<RwLock<Option<String>>>,
    /// 旧认证数据迁移失败时的状态消息
    migration_error: Arc<RwLock<Option<String>>>,
    /// Negative cache of GitHub tokens rejected by the Copilot token exchange
    /// (PROV-09): `account_id -> (github_token, rejected_at)`.
    token_failures: Arc<RwLock<HashMap<String, (String, std::time::Instant)>>>,
    /// Last transient token refresh failure per account (CCS-077 / P3-10).
    transient_refresh_failures: Arc<RwLock<HashMap<String, std::time::Instant>>>,
    /// Serializes "snapshot + write" of the store file (CCS-060), so a save
    /// holding an older snapshot never overwrites a newer one.
    storage_lock: Arc<Mutex<()>>,
    /// GitHub tokens in the OS keychain (CCS-038).
    token_vault: crate::secrets::oauth_tokens::OAuthTokenVault,
}

/// How long a GitHub token rejected with 401/403 is not retried (PROV-09).
const GITHUB_TOKEN_FAILURE_BACKOFF: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl CopilotAuthManager {
    /// 创建新的认证管理器
    pub fn new(data_dir: PathBuf) -> Self {
        Self::with_token_vault(
            data_dir,
            crate::secrets::oauth_tokens::OAuthTokenVault::new("copilot"),
        )
    }

    fn with_token_vault(
        data_dir: PathBuf,
        token_vault: crate::secrets::oauth_tokens::OAuthTokenVault,
    ) -> Self {
        let storage_path = data_dir.join("copilot_auth.json");

        let manager = Self {
            accounts: Arc::new(RwLock::new(HashMap::new())),
            default_account_id: Arc::new(RwLock::new(None)),
            refresh_locks: Arc::new(RwLock::new(HashMap::new())),
            copilot_tokens: Arc::new(RwLock::new(HashMap::new())),
            copilot_models: Arc::new(RwLock::new(HashMap::new())),
            api_endpoints: Arc::new(RwLock::new(HashMap::new())),
            endpoint_locks: Arc::new(RwLock::new(HashMap::new())),
            storage_path,
            pending_migration: Arc::new(RwLock::new(None)),
            migration_error: Arc::new(RwLock::new(None)),
            token_failures: Arc::new(RwLock::new(HashMap::new())),
            transient_refresh_failures: Arc::new(RwLock::new(HashMap::new())),
            storage_lock: Arc::new(Mutex::new(())),
            token_vault,
        };

        // 尝试从磁盘加载（同步，不发起网络请求）
        if let Err(e) = manager.load_from_disk_sync() {
            log::warn!("[CopilotAuth] 加载存储失败: {e}");
        }

        manager
    }

    // ==================== 多账号管理方法 ====================

    /// 列出所有已认证的账号
    pub async fn list_accounts(&self) -> Vec<GitHubAccount> {
        let accounts = self.accounts.read().await.clone();
        let default_account_id = self.resolve_default_account_id().await;
        Self::sorted_accounts(&accounts, default_account_id.as_deref())
    }

    /// 获取指定账号信息
    pub async fn get_account(&self, account_id: &str) -> Option<GitHubAccount> {
        let accounts = self.accounts.read().await;
        accounts.get(account_id).map(GitHubAccount::from)
    }

    /// 移除指定账号
    pub async fn remove_account(&self, account_id: &str) -> Result<(), CopilotAuthError> {
        log::info!(
            "[CopilotAuth] 移除账号: {account_id}",
            account_id = crate::secrets::log_id(account_id)
        );

        {
            let mut accounts = self.accounts.write().await;
            if accounts.remove(account_id).is_none() {
                return Err(CopilotAuthError::AccountNotFound(account_id.to_string()));
            }
        }
        self.token_vault.forget(account_id);

        // 同时移除缓存的 Copilot token
        {
            let mut tokens = self.copilot_tokens.write().await;
            tokens.remove(account_id);
        }
        {
            let mut models = self.copilot_models.write().await;
            models.remove(account_id);
        }
        {
            let mut refresh_locks = self.refresh_locks.write().await;
            refresh_locks.remove(account_id);
        }
        // 清理 API 端点缓存
        {
            let mut api_endpoints = self.api_endpoints.write().await;
            api_endpoints.remove(account_id);
        }
        {
            let mut endpoint_locks = self.endpoint_locks.write().await;
            endpoint_locks.remove(account_id);
        }

        {
            let accounts = self.accounts.read().await;
            let mut default_account_id = self.default_account_id.write().await;
            if default_account_id.as_deref() == Some(account_id) {
                *default_account_id = Self::fallback_default_account_id(&accounts);
            }
        }

        // 持久化
        self.save_to_disk().await?;

        Ok(())
    }

    /// 添加新账号（内部方法，在 OAuth 完成后调用）
    async fn add_account_internal(
        &self,
        github_token: String,
        user: GitHubUser,
        github_domain: String,
    ) -> Result<GitHubAccount, CopilotAuthError> {
        let account_id = composite_account_id(&github_domain, user.id);
        let now = chrono::Utc::now().timestamp();

        let account_data = GitHubAccountData {
            github_token,
            token_in_keychain: false,
            user: user.clone(),
            authenticated_at: now,
            github_domain: github_domain.clone(),
        };

        let account = GitHubAccount {
            id: account_id.clone(),
            login: user.login.clone(),
            avatar_url: user.avatar_url.clone(),
            authenticated_at: now,
            github_domain,
            reauth_required: false,
        };

        {
            let mut accounts = self.accounts.write().await;
            accounts.insert(account_id, account_data);
        }

        {
            let mut default_account_id = self.default_account_id.write().await;
            if default_account_id.is_none() {
                *default_account_id = Some(account.id.clone());
            }
        }

        self.set_migration_error(None).await;

        // 持久化
        self.save_to_disk().await?;

        log::info!(
            "[CopilotAuth] 添加账号成功: {}",
            crate::secrets::log_id(&user.login)
        );

        Ok(account)
    }

    /// 设置默认账号
    pub async fn set_default_account(&self, account_id: &str) -> Result<(), CopilotAuthError> {
        {
            let accounts = self.accounts.read().await;
            if !accounts.contains_key(account_id) {
                return Err(CopilotAuthError::AccountNotFound(account_id.to_string()));
            }
        }

        {
            let mut default_account_id = self.default_account_id.write().await;
            *default_account_id = Some(account_id.to_string());
        }

        self.save_to_disk().await?;
        Ok(())
    }

    // ==================== 设备码流程 ====================

    /// 启动设备码流程
    pub async fn start_device_flow(
        &self,
        github_domain: Option<&str>,
    ) -> Result<GitHubDeviceCodeResponse, CopilotAuthError> {
        let domain = match github_domain {
            Some(d) => normalize_github_domain(d)?,
            None => DEFAULT_GITHUB_DOMAIN.to_string(),
        };
        log::info!("[CopilotAuth] 启动设备码流程 (domain: {domain})");

        let response = crate::proxy::http_client::get()
            .post(github_device_code_url(&domain))
            .header("Accept", "application/json")
            .header("User-Agent", COPILOT_USER_AGENT)
            .form(&[
                ("client_id", github_client_id(&domain)),
                ("scope", "read:user"),
            ])
            .timeout(CONTROL_PLANE_TIMEOUT)
            .send()
            .await?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(CopilotAuthError::NetworkError(format!(
                "GitHub 设备码请求失败: {status} - {text}"
            )));
        }

        let device_code: GitHubDeviceCodeResponse = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        log::info!(
            "[CopilotAuth] 获取设备码成功，user_code: {}",
            device_code.user_code
        );

        Ok(device_code)
    }

    /// 轮询获取 OAuth Token（返回新添加的账号，如果成功）
    pub async fn poll_for_token(
        &self,
        device_code: &str,
        github_domain: Option<&str>,
    ) -> Result<Option<GitHubAccount>, CopilotAuthError> {
        let domain = match github_domain {
            Some(d) => normalize_github_domain(d)?,
            None => DEFAULT_GITHUB_DOMAIN.to_string(),
        };
        log::debug!("[CopilotAuth] 轮询 OAuth Token (domain: {domain})");

        let response = crate::proxy::http_client::get()
            .post(github_oauth_token_url(&domain))
            .header("Accept", "application/json")
            .header("User-Agent", COPILOT_USER_AGENT)
            .form(&[
                ("client_id", github_client_id(&domain)),
                ("device_code", device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .timeout(CONTROL_PLANE_TIMEOUT)
            .send()
            .await?;

        let oauth_response: GitHubOAuthResponse = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        // 检查错误
        if let Some(error) = oauth_response.error {
            return Err(device_flow_error(
                &error,
                oauth_response.interval,
                oauth_response.error_description,
            ));
        }

        // 获取 access_token
        let access_token = oauth_response
            .access_token
            .ok_or_else(|| CopilotAuthError::ParseError("缺少 access_token".to_string()))?;

        log::info!("[CopilotAuth] OAuth Token 获取成功");

        // 获取用户信息
        let user = self
            .fetch_user_info_with_token(&access_token, &domain)
            .await?;

        // GHES 无需换取 Copilot Token，直接使用 OAuth token 作为 Bearer
        // 参考 OpenCode 的实现：GHE Copilot 直接用 OAuth token 调用 copilot-api.{domain}
        if !is_ghes(&domain) {
            // github.com：验证 Copilot 订阅（获取 Copilot Token）
            self.fetch_copilot_token_with_github_token(
                &access_token,
                &user.id.to_string(),
                &domain,
            )
            .await?;
        } else {
            log::info!("[CopilotAuth] GHES 账号，跳过 Copilot Token 兑换，直接使用 OAuth token");
        }

        // 添加账号
        let account = self
            .add_account_internal(access_token, user, domain)
            .await?;

        Ok(Some(account))
    }

    // ==================== Token 获取方法 ====================

    /// 获取指定账号的有效 Copilot Token（自动刷新）
    pub async fn get_valid_token_for_account(
        &self,
        account_id: &str,
    ) -> Result<String, CopilotAuthError> {
        // 确保迁移完成
        self.ensure_migration_complete().await?;

        // GHES 账号直接使用 GitHub OAuth token，无需 Copilot token 交换
        let domain = self.get_account_domain(account_id).await;
        if is_ghes(&domain) {
            let accounts = self.accounts.read().await;
            return accounts
                .get(account_id)
                .map(|a| a.github_token.clone())
                .ok_or_else(|| CopilotAuthError::AccountNotFound(account_id.to_string()));
        }

        // 检查缓存的 token
        {
            let tokens = self.copilot_tokens.read().await;
            if let Some(copilot_token) = tokens.get(account_id) {
                if !copilot_token.is_expiring_soon() {
                    return Ok(copilot_token.token.clone());
                }
            }
        }

        // 需要刷新
        log::info!(
            "[CopilotAuth] 账号 {account_id} 的 Copilot Token 需要刷新",
            account_id = crate::secrets::log_id(account_id)
        );

        let refresh_lock = self.get_refresh_lock(account_id).await;
        let _refresh_guard = refresh_lock.lock().await;

        // double-check：等待锁期间可能已由其他请求刷新完成
        {
            let tokens = self.copilot_tokens.read().await;
            if let Some(copilot_token) = tokens.get(account_id) {
                if !copilot_token.is_expiring_soon() {
                    return Ok(copilot_token.token.clone());
                }
            }
        }

        // 获取账号的 GitHub token
        let (github_token, domain) = {
            let accounts = self.accounts.read().await;
            let account = accounts
                .get(account_id)
                .ok_or_else(|| CopilotAuthError::AccountNotFound(account_id.to_string()))?;
            (account.github_token.clone(), account.github_domain.clone())
        };

        if self
            .github_token_recently_rejected(account_id, &github_token)
            .await
        {
            log::warn!(
                "[CopilotAuth] 账号 {account_id} 的 GitHub token 最近被拒绝，跳过刷新（需要重新登录）", account_id = crate::secrets::log_id(account_id)
            );
            return Err(CopilotAuthError::GitHubTokenInvalid);
        }

        // P3-10: a refresh that just failed transiently is shared with every
        // waiter queued behind it (and later requests) for the backoff window,
        // instead of each of them retrying against a hanging endpoint.
        if self.refresh_recently_failed(account_id).await {
            if let Some(token) = self.cached_unexpired_token(account_id).await {
                return Ok(token);
            }
            return Err(CopilotAuthError::CopilotTokenFetchFailed(
                "token refresh failed recently, retrying later".to_string(),
            ));
        }

        // 刷新 Copilot token
        match self
            .fetch_copilot_token_with_github_token(&github_token, account_id, &domain)
            .await
        {
            Ok(_) => {
                self.token_failures.write().await.remove(account_id);
                self.transient_refresh_failures
                    .write()
                    .await
                    .remove(account_id);
            }
            Err(CopilotAuthError::GitHubTokenInvalid) => {
                self.token_failures.write().await.insert(
                    account_id.to_string(),
                    (github_token.clone(), std::time::Instant::now()),
                );
                if let Some(token) = self.cached_unexpired_token(account_id).await {
                    log::warn!(
                        "[CopilotAuth] 账号 {account_id} 刷新被拒绝，沿用尚未过期的缓存 Token",
                        account_id = crate::secrets::log_id(account_id)
                    );
                    return Ok(token);
                }
                return Err(CopilotAuthError::GitHubTokenInvalid);
            }
            Err(error) => {
                self.transient_refresh_failures
                    .write()
                    .await
                    .insert(account_id.to_string(), std::time::Instant::now());
                // PERF-44: a transient refresh failure inside the refresh
                // buffer must not reject requests the cached token can serve.
                if let Some(token) = self.cached_unexpired_token(account_id).await {
                    log::warn!(
                        "[CopilotAuth] 账号 {account_id} 刷新失败（{error}），沿用尚未过期的缓存 Token", account_id = crate::secrets::log_id(account_id)
                    );
                    return Ok(token);
                }
                return Err(error);
            }
        }

        // 返回新 token
        let tokens = self.copilot_tokens.read().await;
        tokens.get(account_id).map(|t| t.token.clone()).ok_or(
            CopilotAuthError::CopilotTokenFetchFailed("刷新后仍无令牌".to_string()),
        )
    }

    /// Whether a transient refresh failure for `account_id` is within
    /// [`TRANSIENT_REFRESH_BACKOFF`].
    async fn refresh_recently_failed(&self, account_id: &str) -> bool {
        self.transient_refresh_failures
            .read()
            .await
            .get(account_id)
            .is_some_and(|at| at.elapsed() < TRANSIENT_REFRESH_BACKOFF)
    }

    /// Cached Copilot token for `account_id` if it has not actually expired yet.
    async fn cached_unexpired_token(&self, account_id: &str) -> Option<String> {
        self.copilot_tokens
            .read()
            .await
            .get(account_id)
            .filter(|t| !t.is_expired())
            .map(|t| t.token.clone())
    }

    /// 获取有效的 Copilot Token（向后兼容：使用第一个账号）
    pub async fn get_valid_token(&self) -> Result<String, CopilotAuthError> {
        // 确保迁移完成
        self.ensure_migration_complete().await?;

        match self.resolve_default_account_id().await {
            Some(id) => self.get_valid_token_for_account(&id).await,
            None => Err(CopilotAuthError::GitHubTokenInvalid),
        }
    }

    // ==================== 模型和使用量 ====================

    /// 获取指定账号的 Copilot 可用模型列表
    pub async fn fetch_models_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<CopilotModel>, CopilotAuthError> {
        self.ensure_migration_complete().await?;

        if let Some(cached) = self.cached_models_for_account(account_id).await {
            return Ok(cached);
        }

        let models = self.fetch_models_for_account_uncached(account_id).await?;
        {
            let mut cache = self.copilot_models.write().await;
            cache.insert(
                account_id.to_string(),
                CachedCopilotModels::new(models.clone()),
            );
        }
        Ok(models)
    }

    /// Whether `github_token` was rejected for `account_id` within
    /// [`GITHUB_TOKEN_FAILURE_BACKOFF`]. A new login (different token) is never
    /// blocked by an old failure.
    async fn github_token_recently_rejected(&self, account_id: &str, github_token: &str) -> bool {
        self.token_failures
            .read()
            .await
            .get(account_id)
            .is_some_and(|(token, at)| {
                token == github_token && at.elapsed() < GITHUB_TOKEN_FAILURE_BACKOFF
            })
    }

    /// The cached `/models` list for an account, if it is still within
    /// [`COPILOT_MODELS_CACHE_TTL`].
    async fn cached_models_for_account(&self, account_id: &str) -> Option<Vec<CopilotModel>> {
        let models = self.copilot_models.read().await;
        models
            .get(account_id)
            .filter(|cached| cached.is_fresh())
            .map(|cached| cached.models.clone())
    }

    /// Drop the cached `/models` list so the next lookup refetches it, e.g.
    /// after an upstream `model_not_supported` error (PROV-41).
    pub async fn invalidate_models_cache(&self, account_id: &str) {
        self.copilot_models.write().await.remove(account_id);
    }

    /// React to a failed upstream Copilot response: an HTTP 400
    /// `model_not_supported` means the cached `/models` list (used for live
    /// model resolution) is stale, so drop it for the provider's account
    /// (`None` = the default account) and let the next request refetch it.
    /// Returns whether the cache was invalidated.
    pub async fn note_upstream_error(
        &self,
        account_id: Option<&str>,
        status: u16,
        body: Option<&str>,
    ) -> bool {
        if status == 401 {
            // B4-08: the upstream rejected the cached Copilot token (revoked
            // or expired early); drop it so the next request refreshes.
            let account_id = match account_id {
                Some(id) => Some(id.to_string()),
                None => self.resolve_default_account_id().await,
            };
            let Some(account_id) = account_id else {
                return false;
            };
            return self
                .copilot_tokens
                .write()
                .await
                .remove(&account_id)
                .is_some();
        }
        if !is_model_not_supported_error(status, body) {
            return false;
        }
        let account_id = match account_id {
            Some(id) => Some(id.to_string()),
            None => self.resolve_default_account_id().await,
        };
        let Some(account_id) = account_id else {
            return false;
        };
        log::info!(
            "[Copilot] upstream model_not_supported, refreshing model list for {account_id}",
            account_id = crate::secrets::log_id(&account_id)
        );
        self.invalidate_models_cache(&account_id).await;
        true
    }

    async fn fetch_models_for_account_uncached(
        &self,
        account_id: &str,
    ) -> Result<Vec<CopilotModel>, CopilotAuthError> {
        let copilot_token = self.get_valid_token_for_account(account_id).await?;

        // 使用 get_api_endpoint() 动态解析 Copilot API 基础 URL。
        // 对于 github.com 账号，会查询 /copilot_internal/user 获取 endpoints.api 字段。
        // 对于 GHES 账号，/copilot_internal/user 可能不返回 endpoints——此时
        // get_api_endpoint() 会回退到 copilot_api_base(&domain)，与之前的静态 URL
        // 拼接结果一致。该回退行为是安全且符合预期的。
        let api_base = self.get_api_endpoint(account_id).await;
        let models_url = format!("{}/models", api_base);

        log::info!(
            "[CopilotAuth] 获取账号 {account_id} 的 Copilot 可用模型",
            account_id = crate::secrets::log_id(account_id)
        );

        let response = crate::proxy::http_client::get()
            .get(&models_url)
            .header("Authorization", format!("Bearer {copilot_token}"))
            .header("Content-Type", "application/json")
            .header("copilot-integration-id", "vscode-chat")
            .header("editor-version", COPILOT_EDITOR_VERSION)
            .header("editor-plugin-version", COPILOT_PLUGIN_VERSION)
            .header("user-agent", COPILOT_USER_AGENT)
            .header("x-github-api-version", COPILOT_API_VERSION)
            .timeout(CONTROL_PLANE_TIMEOUT)
            .send()
            .await?;

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(CopilotAuthError::CopilotTokenFetchFailed(format!(
                "获取模型列表失败: {status} - {text}"
            )));
        }

        let models_response: CopilotModelsResponse = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        let models: Vec<CopilotModel> = models_response
            .data
            .into_iter()
            .filter(|m| m.model_picker_enabled)
            .map(|m| CopilotModel {
                id: m.id,
                name: m.name,
                vendor: m.vendor,
                model_picker_enabled: m.model_picker_enabled,
            })
            .collect();

        log::info!("[CopilotAuth] 获取到 {} 个可用模型", models.len());

        Ok(models)
    }

    pub async fn get_model_vendor_for_account(
        &self,
        account_id: &str,
        model_id: &str,
    ) -> Result<Option<String>, CopilotAuthError> {
        let models = self.fetch_models_for_account(account_id).await?;
        Ok(models
            .into_iter()
            .find(|model| model.id == model_id)
            .map(|model| model.vendor))
    }

    /// 获取 Copilot 可用模型列表（向后兼容：使用第一个账号）
    pub async fn fetch_models(&self) -> Result<Vec<CopilotModel>, CopilotAuthError> {
        match self.resolve_default_account_id().await {
            Some(id) => self.fetch_models_for_account(&id).await,
            None => Err(CopilotAuthError::GitHubTokenInvalid),
        }
    }

    pub async fn get_model_vendor(
        &self,
        model_id: &str,
    ) -> Result<Option<String>, CopilotAuthError> {
        match self.resolve_default_account_id().await {
            Some(id) => self.get_model_vendor_for_account(&id, model_id).await,
            None => Err(CopilotAuthError::GitHubTokenInvalid),
        }
    }

    /// 获取指定账号的 Copilot 使用量信息
    pub async fn fetch_usage_for_account(
        &self,
        account_id: &str,
    ) -> Result<CopilotUsageResponse, CopilotAuthError> {
        self.resolve_keychain_tokens().await;
        let (github_token, domain) = {
            let accounts = self.accounts.read().await;
            let account = accounts
                .get(account_id)
                .ok_or_else(|| CopilotAuthError::AccountNotFound(account_id.to_string()))?;
            (account.github_token.clone(), account.github_domain.clone())
        };

        log::info!(
            "[CopilotAuth] 获取账号 {account_id} 的 Copilot 使用量",
            account_id = crate::secrets::log_id(account_id)
        );

        let response = crate::proxy::http_client::get()
            .get(copilot_usage_url(&domain))
            .header("Authorization", format!("token {github_token}"))
            .header("Content-Type", "application/json")
            .header("editor-version", COPILOT_EDITOR_VERSION)
            .header("editor-plugin-version", COPILOT_PLUGIN_VERSION)
            .header("user-agent", COPILOT_USER_AGENT)
            .header("x-github-api-version", COPILOT_API_VERSION)
            .timeout(CONTROL_PLANE_TIMEOUT)
            .send()
            .await?;

        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(CopilotAuthError::GitHubTokenInvalid);
        }

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(CopilotAuthError::CopilotTokenFetchFailed(format!(
                "获取使用量失败: {status} - {text}"
            )));
        }

        let usage: CopilotUsageResponse = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        // 存储动态 API 端点（如果有）
        if let Some(ref endpoints) = usage.endpoints {
            let mut api_endpoints = self.api_endpoints.write().await;
            api_endpoints.insert(account_id.to_string(), endpoints.api.clone());
            // 使用 debug 级别避免在日志中暴露企业内部域名
            log::debug!("[CopilotAuth] 账号 {account_id} 已保存动态 API 端点");
        }

        log::info!(
            "[CopilotAuth] 获取使用量成功，计划: {}, 重置日期: {}",
            usage.copilot_plan,
            usage.quota_reset_date
        );

        Ok(usage)
    }

    /// 获取 Copilot 使用量信息（向后兼容：使用第一个账号）
    pub async fn fetch_usage(&self) -> Result<CopilotUsageResponse, CopilotAuthError> {
        match self.resolve_default_account_id().await {
            Some(id) => self.fetch_usage_for_account(&id).await,
            None => Err(CopilotAuthError::GitHubTokenInvalid),
        }
    }

    // ==================== 状态查询 ====================

    /// 获取指定账号的 API 端点（缓存命中直接返回，未命中则从 API 惰性拉取）
    pub async fn get_api_endpoint(&self, account_id: &str) -> String {
        let _ = self.ensure_migration_complete().await;

        {
            let endpoints = self.api_endpoints.read().await;
            if let Some(endpoint) = endpoints.get(account_id) {
                return endpoint.clone();
            }
        }

        // 用锁串行化同一账号的并发拉取，避免对 GitHub API 的重复请求
        let lock = self.get_endpoint_lock(account_id).await;
        let _guard = lock.lock().await;

        // 持锁后二次检查：可能已由其他请求填充
        {
            let endpoints = self.api_endpoints.read().await;
            if let Some(endpoint) = endpoints.get(account_id) {
                return endpoint.clone();
            }
        }

        match self.fetch_and_cache_endpoint(account_id).await {
            Ok(endpoint) => endpoint,
            Err(e) => {
                log::debug!(
                    "[CopilotAuth] 获取账号 {account_id} 动态 API 端点失败: {e}，使用默认值"
                );
                let domain = self.get_account_domain(account_id).await;
                copilot_api_base(&domain)
            }
        }
    }

    /// 获取默认账号的 API 端点
    pub async fn get_default_api_endpoint(&self) -> String {
        let _ = self.ensure_migration_complete().await;

        match self.resolve_default_account_id().await {
            Some(id) => self.get_api_endpoint(&id).await,
            None => {
                // 无账号时回退到 github.com 的默认端点
                copilot_api_base(DEFAULT_GITHUB_DOMAIN)
            }
        }
    }

    async fn fetch_and_cache_endpoint(&self, account_id: &str) -> Result<String, CopilotAuthError> {
        let (github_token, domain) = {
            let accounts = self.accounts.read().await;
            let account = accounts
                .get(account_id)
                .ok_or_else(|| CopilotAuthError::AccountNotFound(account_id.to_string()))?;
            (account.github_token.clone(), account.github_domain.clone())
        };

        log::debug!("[CopilotAuth] 为账号 {account_id} 惰性拉取动态 API 端点");

        let response = crate::proxy::http_client::get()
            .get(copilot_usage_url(&domain))
            .header("Authorization", format!("token {github_token}"))
            .header("Content-Type", "application/json")
            .header("editor-version", COPILOT_EDITOR_VERSION)
            .header("editor-plugin-version", COPILOT_PLUGIN_VERSION)
            .header("user-agent", COPILOT_USER_AGENT)
            .header("x-github-api-version", COPILOT_API_VERSION)
            .timeout(CONTROL_PLANE_TIMEOUT)
            .send()
            .await?;

        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(CopilotAuthError::GitHubTokenInvalid);
        }

        if !response.status().is_success() {
            return Err(CopilotAuthError::CopilotTokenFetchFailed(format!(
                "获取 API 端点失败: {}",
                response.status()
            )));
        }

        let usage: CopilotUsageResponse = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        let endpoint = match usage.endpoints {
            Some(endpoints) => endpoints.api.clone(),
            None => copilot_api_base(&domain),
        };

        // 缓存端点（包括默认值），避免重复请求
        let mut api_endpoints = self.api_endpoints.write().await;
        api_endpoints.insert(account_id.to_string(), endpoint.clone());
        log::debug!("[CopilotAuth] 账号 {account_id} 已缓存 API 端点");

        Ok(endpoint)
    }

    async fn get_endpoint_lock(&self, account_id: &str) -> Arc<Mutex<()>> {
        {
            let locks = self.endpoint_locks.read().await;
            if let Some(lock) = locks.get(account_id) {
                return Arc::clone(lock);
            }
        }

        let mut locks = self.endpoint_locks.write().await;
        Arc::clone(
            locks
                .entry(account_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    /// 获取认证状态（支持多账号）
    pub async fn get_status(&self) -> CopilotAuthStatus {
        // 确保迁移完成
        let _ = self.ensure_migration_complete().await;

        let accounts = self.accounts.read().await.clone();
        let default_account_id = self.resolve_default_account_id().await;
        let copilot_tokens = self.copilot_tokens.read().await.clone();
        let migration_error = self.migration_error.read().await.clone();

        let account_list = Self::sorted_accounts(&accounts, default_account_id.as_deref());
        let authenticated = !account_list.is_empty();
        let username = default_account_id
            .as_ref()
            .and_then(|id| accounts.get(id))
            .map(|a| a.user.login.clone())
            .or_else(|| account_list.first().map(|a| a.login.clone()));

        // 获取默认账号的过期时间
        let expires_at = default_account_id
            .as_ref()
            .and_then(|id| copilot_tokens.get(id))
            .map(|t| t.expires_at);

        CopilotAuthStatus {
            accounts: account_list,
            default_account_id,
            migration_error,
            authenticated,
            username,
            expires_at,
        }
    }

    /// 检查是否已认证（有任意账号）
    pub async fn is_authenticated(&self) -> bool {
        let accounts = self.accounts.read().await;
        !accounts.is_empty()
    }

    /// 清除所有认证（登出所有账号）
    pub async fn clear_auth(&self) -> Result<(), CopilotAuthError> {
        log::info!("[CopilotAuth] 清除所有认证");

        // 先清理内存状态，确保即使文件删除失败用户也能看到已登出
        {
            let mut accounts = self.accounts.write().await;
            for account_id in accounts.keys() {
                self.token_vault.forget(account_id);
            }
            accounts.clear();
        }
        {
            let mut default_account_id = self.default_account_id.write().await;
            default_account_id.take();
        }
        self.set_migration_error(None).await;
        {
            let mut tokens = self.copilot_tokens.write().await;
            tokens.clear();
        }
        {
            let mut models = self.copilot_models.write().await;
            models.clear();
        }
        {
            let mut refresh_locks = self.refresh_locks.write().await;
            refresh_locks.clear();
        }
        // 清理 API 端点缓存
        {
            let mut api_endpoints = self.api_endpoints.write().await;
            api_endpoints.clear();
        }
        {
            let mut endpoint_locks = self.endpoint_locks.write().await;
            endpoint_locks.clear();
        }

        // 最后删除存储文件（与 save_to_disk 共用持久化锁）
        let _persist = self.storage_lock.lock().await;
        if self.storage_path.exists() {
            std::fs::remove_file(&self.storage_path)?;
        }

        Ok(())
    }

    // ==================== 内部方法 ====================

    fn fallback_default_account_id(
        accounts: &HashMap<String, GitHubAccountData>,
    ) -> Option<String> {
        accounts
            .iter()
            .max_by(|(id_a, a), (id_b, b)| {
                a.authenticated_at
                    .cmp(&b.authenticated_at)
                    .then_with(|| id_b.cmp(id_a))
            })
            .map(|(id, _)| id.clone())
    }

    fn sorted_accounts(
        accounts: &HashMap<String, GitHubAccountData>,
        default_account_id: Option<&str>,
    ) -> Vec<GitHubAccount> {
        let mut account_list: Vec<GitHubAccount> =
            accounts.values().map(GitHubAccount::from).collect();
        account_list.sort_by(|a, b| {
            let a_default = default_account_id == Some(a.id.as_str());
            let b_default = default_account_id == Some(b.id.as_str());

            b_default
                .cmp(&a_default)
                .then_with(|| b.authenticated_at.cmp(&a.authenticated_at))
                .then_with(|| a.login.cmp(&b.login))
        });
        account_list
    }

    async fn resolve_default_account_id(&self) -> Option<String> {
        let stored_default = self.default_account_id.read().await.clone();
        let accounts = self.accounts.read().await;

        if let Some(default_id) = stored_default {
            if accounts.contains_key(&default_id) {
                return Some(default_id);
            }
        }

        Self::fallback_default_account_id(&accounts)
    }

    /// 获取指定账号的 GitHub 域名
    async fn get_account_domain(&self, account_id: &str) -> String {
        let accounts = self.accounts.read().await;
        accounts
            .get(account_id)
            .map(|a| a.github_domain.clone())
            .unwrap_or_else(|| DEFAULT_GITHUB_DOMAIN.to_string())
    }

    async fn get_refresh_lock(&self, account_id: &str) -> Arc<Mutex<()>> {
        {
            let refresh_locks = self.refresh_locks.read().await;
            if let Some(lock) = refresh_locks.get(account_id) {
                return Arc::clone(lock);
            }
        }

        let mut refresh_locks = self.refresh_locks.write().await;
        Arc::clone(
            refresh_locks
                .entry(account_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    async fn set_migration_error(&self, message: Option<String>) {
        let mut migration_error = self.migration_error.write().await;
        *migration_error = message;
    }

    /// Write the store through the shared atomic writer (CCS-060): temp file
    /// with 0600, fsync, replace without deleting the old file first
    /// (ReplaceFileW on Windows), temp file removed on failure.
    fn write_store_atomic(&self, content: &str) -> Result<(), CopilotAuthError> {
        crate::config::atomic_write_private(&self.storage_path, content.as_bytes())
            .map_err(|e| CopilotAuthError::IoError(e.to_string()))
    }

    /// 使用指定 token 获取 GitHub 用户信息
    async fn fetch_user_info_with_token(
        &self,
        github_token: &str,
        domain: &str,
    ) -> Result<GitHubUser, CopilotAuthError> {
        let response = crate::proxy::http_client::get()
            .get(github_user_url(domain))
            .header("Authorization", format!("token {github_token}"))
            .header("User-Agent", COPILOT_USER_AGENT)
            .header("Editor-Version", COPILOT_EDITOR_VERSION)
            .header("Editor-Plugin-Version", COPILOT_PLUGIN_VERSION)
            .timeout(CONTROL_PLANE_TIMEOUT)
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(CopilotAuthError::GitHubTokenInvalid);
        }

        let user: GitHubUser = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        log::info!(
            "[CopilotAuth] 获取用户信息成功: {}",
            crate::secrets::log_id(&user.login)
        );

        Ok(user)
    }

    /// 使用 GitHub token 获取 Copilot Token
    async fn fetch_copilot_token_with_github_token(
        &self,
        github_token: &str,
        account_id: &str,
        domain: &str,
    ) -> Result<(), CopilotAuthError> {
        log::debug!("[CopilotAuth] 获取账号 {account_id} 的 Copilot Token (domain: {domain})");

        let response = crate::proxy::http_client::get()
            .get(copilot_token_url(domain))
            .header("Authorization", format!("token {github_token}"))
            .header("User-Agent", COPILOT_USER_AGENT)
            .header("Editor-Version", COPILOT_EDITOR_VERSION)
            .header("Editor-Plugin-Version", COPILOT_PLUGIN_VERSION)
            .timeout(TOKEN_REFRESH_TIMEOUT)
            .send()
            .await?;

        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(CopilotAuthError::GitHubTokenInvalid);
        }

        if response.status() == reqwest::StatusCode::FORBIDDEN {
            return Err(CopilotAuthError::NoCopilotSubscription);
        }

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            return Err(CopilotAuthError::CopilotTokenFetchFailed(format!(
                "{status}: {text}"
            )));
        }

        let token_response: CopilotTokenResponse = response
            .json()
            .await
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        log::info!(
            "[CopilotAuth] 账号 {} 的 Copilot Token 获取成功，过期时间: {}",
            crate::secrets::log_id(account_id),
            token_response.expires_at
        );

        let copilot_token = CopilotToken {
            token: token_response.token,
            expires_at: token_response.expires_at,
        };

        let mut tokens = self.copilot_tokens.write().await;
        tokens.insert(account_id.to_string(), copilot_token);

        Ok(())
    }

    // ==================== 存储和迁移 ====================

    /// 从磁盘加载（仅加载 token，不发起网络请求）
    fn load_from_disk_sync(&self) -> Result<(), CopilotAuthError> {
        if !self.storage_path.exists() {
            return Ok(());
        }

        let content = std::fs::read_to_string(&self.storage_path)?;
        let store: CopilotAuthStore = serde_json::from_str(&content)
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        if store.version >= 2 {
            // v2 多账号格式
            self.token_vault.set_namespace(store.keychain_namespace);
            let mut loaded = store.accounts;
            let mut plaintext = false;
            for (account_id, account) in loaded.iter_mut() {
                plaintext |= self.token_vault.internalize(
                    account_id,
                    &mut account.github_token,
                    &mut account.token_in_keychain,
                ) == crate::secrets::oauth_tokens::LoadedToken::Plaintext;
            }
            if let Ok(mut accounts) = self.accounts.try_write() {
                *accounts = loaded;
                log::info!("[CopilotAuth] 从磁盘加载 {} 个账号", accounts.len());
            }
            if let Ok(mut default_account_id) = self.default_account_id.try_write() {
                *default_account_id = store.default_account_id;
                if default_account_id.is_none() {
                    if let Ok(accounts) = self.accounts.try_read() {
                        *default_account_id = Self::fallback_default_account_id(&accounts);
                    }
                }
            }
            if plaintext {
                // One-time migration (CCS-038): move tokens left in the file
                // by older versions to the keychain and rewrite the file.
                if let Err(e) = self.persist_snapshot_sync() {
                    log::warn!("[CopilotAuth] 迁移令牌到钥匙串失败: {e}");
                }
            }
        } else if store.github_token.is_some() {
            // v1 单账号格式，标记待迁移
            log::info!("[CopilotAuth] 检测到旧格式，将在首次访问时迁移");
            if let Ok(mut pending) = self.pending_migration.try_write() {
                *pending = store.github_token;
            }
        }

        Ok(())
    }

    /// 确保迁移完成
    async fn ensure_migration_complete(&self) -> Result<(), CopilotAuthError> {
        self.resolve_keychain_tokens().await;
        let pending = {
            let guard = self.pending_migration.read().await;
            guard.clone()
        };

        if let Some(legacy_token) = pending {
            log::info!("[CopilotAuth] 执行旧格式迁移");

            // 获取用户信息
            match self
                .fetch_user_info_with_token(&legacy_token, DEFAULT_GITHUB_DOMAIN)
                .await
            {
                Ok(user) => {
                    let account_id = composite_account_id(DEFAULT_GITHUB_DOMAIN, user.id);

                    // 尝试获取 Copilot token 验证订阅
                    if let Err(e) = self
                        .fetch_copilot_token_with_github_token(
                            &legacy_token,
                            &account_id,
                            DEFAULT_GITHUB_DOMAIN,
                        )
                        .await
                    {
                        log::warn!("[CopilotAuth] 迁移时验证 Copilot 订阅失败: {e}");
                    }

                    // 添加账号
                    self.add_account_internal(
                        legacy_token,
                        user,
                        DEFAULT_GITHUB_DOMAIN.to_string(),
                    )
                    .await?;
                    self.set_migration_error(None).await;

                    log::info!("[CopilotAuth] 旧格式迁移完成");
                }
                Err(e) => {
                    self.set_migration_error(Some(format!(
                        "Legacy Copilot auth migration failed: {e}"
                    )))
                    .await;
                    log::warn!("[CopilotAuth] 迁移失败，旧 token 可能已失效: {e}");
                }
            }

            // 清除待迁移标记
            {
                let mut pending = self.pending_migration.write().await;
                *pending = None;
            }
        }

        Ok(())
    }

    /// Retry keychain reads that failed at load (CCS-038), so a keychain
    /// unlocked after start is used without a restart.
    async fn resolve_keychain_tokens(&self) {
        let mut accounts = self.accounts.write().await;
        for (account_id, account) in accounts.iter_mut() {
            self.token_vault.resolve(
                account_id,
                &mut account.github_token,
                &mut account.token_in_keychain,
            );
        }
    }

    /// Write `accounts` to disk: tokens go to the keychain first, then the
    /// JSON without them (CCS-038).
    fn write_store(
        &self,
        mut accounts: HashMap<String, GitHubAccountData>,
        default_account_id: Option<String>,
    ) -> Result<usize, CopilotAuthError> {
        for (account_id, account) in accounts.iter_mut() {
            self.token_vault.externalize(
                account_id,
                &mut account.github_token,
                &mut account.token_in_keychain,
            );
        }
        let keychain_namespace = accounts
            .values()
            .any(|a| a.token_in_keychain)
            .then(|| self.token_vault.namespace());
        let store = CopilotAuthStore {
            version: 3,
            accounts,
            default_account_id,
            github_token: None,
            authenticated_at: None,
            keychain_namespace,
        };

        let content = serde_json::to_string_pretty(&store)
            .map_err(|e| CopilotAuthError::ParseError(e.to_string()))?;

        self.write_store_atomic(&content)?;
        Ok(store.accounts.len())
    }

    /// Synchronous save used by the load-time migration (no other task can
    /// hold the locks yet).
    fn persist_snapshot_sync(&self) -> Result<(), CopilotAuthError> {
        let accounts = self
            .accounts
            .try_read()
            .map_err(|e| CopilotAuthError::IoError(e.to_string()))?
            .clone();
        let default_account_id = self
            .default_account_id
            .try_read()
            .map_err(|e| CopilotAuthError::IoError(e.to_string()))?
            .clone();
        self.write_store(accounts, default_account_id).map(|_| ())
    }

    /// 保存到磁盘
    async fn save_to_disk(&self) -> Result<(), CopilotAuthError> {
        // Take the snapshot under the persistence lock: concurrent saves
        // write in order and the last one carries every update (CCS-060).
        let _persist = self.storage_lock.lock().await;
        let accounts = self.accounts.read().await.clone();
        let default_account_id = self.resolve_default_account_id().await;

        let count = self.write_store(accounts, default_account_id)?;

        log::info!("[CopilotAuth] 保存到磁盘成功（{count} 个账号）");

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn token_structs_do_not_debug_print_tokens() {
        let secret = "ghu_secret_value_123";
        let account = GitHubAccountData {
            github_token: secret.into(),
            token_in_keychain: false,
            user: GitHubUser {
                login: "octo".into(),
                id: 1,
                avatar_url: None,
            },
            authenticated_at: 0,
            github_domain: "github.com".into(),
        };
        let mut accounts = HashMap::new();
        accounts.insert("1".to_string(), account.clone());
        let dumps = [
            format!("{account:?}"),
            format!(
                "{:?}",
                CopilotAuthStore {
                    version: 1,
                    accounts,
                    default_account_id: None,
                    github_token: Some(secret.into()),
                    keychain_namespace: None,
                    authenticated_at: None,
                }
            ),
            format!(
                "{:?}",
                CopilotToken {
                    token: secret.into(),
                    expires_at: 0,
                }
            ),
            format!(
                "{:?}",
                GitHubOAuthResponse {
                    access_token: Some(secret.into()),
                    token_type: None,
                    scope: None,
                    error: None,
                    error_description: None,
                    interval: None,
                }
            ),
        ];
        for dump in dumps {
            assert!(!dump.contains(secret), "{dump}");
        }
    }

    #[test]
    fn test_copilot_token_expiry() {
        let now = chrono::Utc::now().timestamp();

        // 未过期的 token (1小时后过期，不在60秒缓冲期内)
        let token = CopilotToken {
            token: "test".to_string(),
            expires_at: now + 3600,
        };
        assert!(!token.is_expiring_soon());

        // 即将过期的 token (30秒后过期，在60秒缓冲期内)
        let token = CopilotToken {
            token: "test".to_string(),
            expires_at: now + 30,
        };
        assert!(token.is_expiring_soon());

        // 已过期的 token (也在缓冲期内)
        let token = CopilotToken {
            token: "test".to_string(),
            expires_at: now - 100,
        };
        assert!(token.is_expiring_soon());
    }

    #[test]
    fn test_auth_status_serialization() {
        let status = CopilotAuthStatus {
            accounts: vec![GitHubAccount {
                id: "12345".to_string(),
                login: "testuser".to_string(),
                avatar_url: Some("https://example.com/avatar.png".to_string()),
                authenticated_at: 1234567890,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
                reauth_required: false,
            }],
            default_account_id: Some("12345".to_string()),
            migration_error: None,
            authenticated: true,
            username: Some("testuser".to_string()),
            expires_at: Some(1234567890),
        };

        let json = serde_json::to_string(&status).unwrap();
        let parsed: CopilotAuthStatus = serde_json::from_str(&json).unwrap();

        assert!(parsed.authenticated);
        assert_eq!(parsed.default_account_id, Some("12345".to_string()));
        assert_eq!(parsed.username, Some("testuser".to_string()));
        assert_eq!(parsed.expires_at, Some(1234567890));
        assert_eq!(parsed.accounts.len(), 1);
        assert_eq!(parsed.accounts[0].id, "12345");
        assert_eq!(parsed.accounts[0].login, "testuser");
    }

    #[test]
    fn test_multi_account_store_serialization() {
        let mut accounts = HashMap::new();
        accounts.insert(
            "12345".to_string(),
            GitHubAccountData {
                github_token: "gho_test_token".to_string(),
                token_in_keychain: false,
                user: GitHubUser {
                    login: "alice".to_string(),
                    id: 12345,
                    avatar_url: Some("https://example.com/alice.png".to_string()),
                },
                authenticated_at: 1700000000,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            },
        );
        accounts.insert(
            "67890".to_string(),
            GitHubAccountData {
                github_token: "gho_test_token_2".to_string(),
                token_in_keychain: false,
                user: GitHubUser {
                    login: "bob".to_string(),
                    id: 67890,
                    avatar_url: None,
                },
                authenticated_at: 1700000001,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            },
        );

        let store = CopilotAuthStore {
            version: 3,
            accounts,
            default_account_id: Some("67890".to_string()),
            github_token: None,
            keychain_namespace: None,
            authenticated_at: None,
        };

        let json = serde_json::to_string_pretty(&store).unwrap();
        let parsed: CopilotAuthStore = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.version, 3);
        assert_eq!(parsed.default_account_id, Some("67890".to_string()));
        assert_eq!(parsed.accounts.len(), 2);
        assert!(parsed.accounts.contains_key("12345"));
        assert!(parsed.accounts.contains_key("67890"));
        assert_eq!(parsed.accounts["12345"].user.login, "alice");
        assert_eq!(parsed.accounts["67890"].user.login, "bob");
    }

    #[test]
    fn test_legacy_format_detection() {
        // 旧格式（v1）
        let legacy_json = r#"{
            "github_token": "gho_legacy_token",
            "authenticated_at": 1700000000
        }"#;

        let store: CopilotAuthStore = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(store.version, 0); // 默认值
        assert!(store.github_token.is_some());
        assert!(store.accounts.is_empty());
    }

    #[test]
    fn test_github_account_from_data() {
        let data = GitHubAccountData {
            github_token: "gho_test".to_string(),
            token_in_keychain: false,
            user: GitHubUser {
                login: "testuser".to_string(),
                id: 99999,
                avatar_url: Some("https://example.com/avatar.png".to_string()),
            },
            authenticated_at: 1700000000,
            github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
        };

        let account = GitHubAccount::from(&data);
        assert_eq!(account.id, "99999");
        assert_eq!(account.login, "testuser");
        assert_eq!(
            account.avatar_url,
            Some("https://example.com/avatar.png".to_string())
        );
        assert_eq!(account.authenticated_at, 1700000000);
    }

    #[test]
    fn test_fallback_default_account_prefers_latest_authenticated() {
        let mut accounts = HashMap::new();
        accounts.insert(
            "12345".to_string(),
            GitHubAccountData {
                github_token: "gho_test_token".to_string(),
                token_in_keychain: false,
                user: GitHubUser {
                    login: "alice".to_string(),
                    id: 12345,
                    avatar_url: None,
                },
                authenticated_at: 1700000000,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            },
        );
        accounts.insert(
            "67890".to_string(),
            GitHubAccountData {
                github_token: "gho_test_token_2".to_string(),
                token_in_keychain: false,
                user: GitHubUser {
                    login: "bob".to_string(),
                    id: 67890,
                    avatar_url: None,
                },
                authenticated_at: 1700000001,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            },
        );

        assert_eq!(
            CopilotAuthManager::fallback_default_account_id(&accounts),
            Some("67890".to_string())
        );
    }

    #[tokio::test]
    async fn test_get_model_vendor_from_cache() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        {
            let mut default_account_id = manager.default_account_id.write().await;
            *default_account_id = Some("12345".to_string());
        }
        {
            let mut accounts = manager.accounts.write().await;
            accounts.insert(
                "12345".to_string(),
                GitHubAccountData {
                    github_token: "gho_test".to_string(),
                    token_in_keychain: false,
                    user: GitHubUser {
                        login: "alice".to_string(),
                        id: 12345,
                        avatar_url: None,
                    },
                    authenticated_at: 1700000000,
                    github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
                },
            );
        }
        {
            let mut models = manager.copilot_models.write().await;
            models.insert(
                "12345".to_string(),
                CachedCopilotModels::new(vec![
                    CopilotModel {
                        id: "gpt-5.4".to_string(),
                        name: "GPT-5.4".to_string(),
                        vendor: "OpenAI".to_string(),
                        model_picker_enabled: true,
                    },
                    CopilotModel {
                        id: "claude-sonnet-4".to_string(),
                        name: "Claude Sonnet 4".to_string(),
                        vendor: "Anthropic".to_string(),
                        model_picker_enabled: true,
                    },
                ]),
            );
        }

        let vendor = manager
            .get_model_vendor_for_account("12345", "gpt-5.4")
            .await
            .unwrap();
        assert_eq!(vendor.as_deref(), Some("OpenAI"));

        let default_vendor = manager.get_model_vendor("claude-sonnet-4").await.unwrap();
        assert_eq!(default_vendor.as_deref(), Some("Anthropic"));
    }

    #[tokio::test]
    async fn test_rejected_github_token_is_negatively_cached() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        manager.token_failures.write().await.insert(
            "12345".to_string(),
            ("gho_old".to_string(), std::time::Instant::now()),
        );
        assert!(
            manager
                .github_token_recently_rejected("12345", "gho_old")
                .await
        );
        assert!(
            !manager
                .github_token_recently_rejected("12345", "gho_new")
                .await
        );
        assert!(
            !manager
                .github_token_recently_rejected("other", "gho_old")
                .await
        );
    }

    #[tokio::test]
    async fn test_models_cache_expires_after_ttl() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        let model = CopilotModel {
            id: "gpt-5.4".to_string(),
            name: "GPT-5.4".to_string(),
            vendor: "OpenAI".to_string(),
            model_picker_enabled: true,
        };
        manager.copilot_models.write().await.insert(
            "fresh".to_string(),
            CachedCopilotModels::new(vec![model.clone()]),
        );
        let stale_at = std::time::Instant::now()
            .checked_sub(COPILOT_MODELS_CACHE_TTL + std::time::Duration::from_secs(1))
            .expect("monotonic clock far enough from boot");
        manager.copilot_models.write().await.insert(
            "stale".to_string(),
            CachedCopilotModels {
                fetched_at: stale_at,
                models: vec![model],
            },
        );

        assert!(manager.cached_models_for_account("fresh").await.is_some());
        assert!(manager.cached_models_for_account("stale").await.is_none());

        manager.invalidate_models_cache("fresh").await;
        assert!(manager.cached_models_for_account("fresh").await.is_none());
    }

    #[tokio::test]
    async fn model_not_supported_upstream_error_invalidates_models_cache() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        let model = CopilotModel {
            id: "gpt-5.4".to_string(),
            name: "GPT-5.4".to_string(),
            vendor: "OpenAI".to_string(),
            model_picker_enabled: true,
        };
        manager
            .copilot_models
            .write()
            .await
            .insert("acct".to_string(), CachedCopilotModels::new(vec![model]));
        let body = r#"{"error":{"message":"The requested model is not supported.","code":"model_not_supported"}}"#;

        // Unrelated errors keep the cache.
        assert!(
            !manager
                .note_upstream_error(
                    Some("acct"),
                    400,
                    Some(r#"{"error":{"code":"invalid_request"}}"#)
                )
                .await
        );
        assert!(
            !manager
                .note_upstream_error(Some("acct"), 500, Some(body))
                .await
        );
        assert!(manager.cached_models_for_account("acct").await.is_some());

        assert!(
            manager
                .note_upstream_error(Some("acct"), 400, Some(body))
                .await
        );
        assert!(manager.cached_models_for_account("acct").await.is_none());
    }

    #[tokio::test]
    async fn test_get_api_endpoint_returns_cached_value() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        // 手动设置 api_endpoints 缓存
        {
            let mut api_endpoints = manager.api_endpoints.write().await;
            api_endpoints.insert(
                "12345".to_string(),
                "https://copilot-api.enterprise.example.com".to_string(),
            );
        }

        let endpoint = manager.get_api_endpoint("12345").await;
        assert_eq!(endpoint, "https://copilot-api.enterprise.example.com");
    }

    #[tokio::test]
    async fn test_get_api_endpoint_returns_default_when_not_cached() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        let endpoint = manager.get_api_endpoint("99999").await;
        assert_eq!(endpoint, "https://api.githubcopilot.com");
    }

    #[tokio::test]
    async fn test_get_default_api_endpoint_uses_default_account() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        // 设置默认账号
        {
            let mut default_account_id = manager.default_account_id.write().await;
            *default_account_id = Some("12345".to_string());
        }
        // 添加账号数据
        {
            let mut accounts = manager.accounts.write().await;
            accounts.insert(
                "12345".to_string(),
                GitHubAccountData {
                    github_token: "gho_test".to_string(),
                    token_in_keychain: false,
                    user: GitHubUser {
                        login: "alice".to_string(),
                        id: 12345,
                        avatar_url: None,
                    },
                    authenticated_at: 1700000000,
                    github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
                },
            );
        }
        // 设置 API endpoint 缓存
        {
            let mut api_endpoints = manager.api_endpoints.write().await;
            api_endpoints.insert(
                "12345".to_string(),
                "https://copilot-api.corp.example.com".to_string(),
            );
        }

        let endpoint = manager.get_default_api_endpoint().await;
        assert_eq!(endpoint, "https://copilot-api.corp.example.com");
    }

    #[tokio::test]
    async fn test_remove_account_clears_api_endpoint_cache() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        // 添加账号数据
        {
            let mut accounts = manager.accounts.write().await;
            accounts.insert(
                "12345".to_string(),
                GitHubAccountData {
                    github_token: "gho_test".to_string(),
                    token_in_keychain: false,
                    user: GitHubUser {
                        login: "alice".to_string(),
                        id: 12345,
                        avatar_url: None,
                    },
                    authenticated_at: 1700000000,
                    github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
                },
            );
        }
        // 设置 API endpoint 缓存
        {
            let mut api_endpoints = manager.api_endpoints.write().await;
            api_endpoints.insert(
                "12345".to_string(),
                "https://copilot-api.enterprise.example.com".to_string(),
            );
        }

        // 确认缓存存在
        {
            let api_endpoints = manager.api_endpoints.read().await;
            assert!(api_endpoints.contains_key("12345"));
        }

        // 移除账号
        manager.remove_account("12345").await.unwrap();

        // 确认缓存已清理
        {
            let api_endpoints = manager.api_endpoints.read().await;
            assert!(!api_endpoints.contains_key("12345"));
        }
    }

    #[tokio::test]
    async fn test_clear_auth_clears_all_api_endpoint_cache() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        // 添加多个账号的 API endpoint 缓存
        {
            let mut api_endpoints = manager.api_endpoints.write().await;
            api_endpoints.insert(
                "12345".to_string(),
                "https://copilot-api.enterprise1.example.com".to_string(),
            );
            api_endpoints.insert(
                "67890".to_string(),
                "https://copilot-api.enterprise2.example.com".to_string(),
            );
        }

        // 确认缓存存在
        {
            let api_endpoints = manager.api_endpoints.read().await;
            assert_eq!(api_endpoints.len(), 2);
        }

        // 清除所有认证
        manager.clear_auth().await.unwrap();

        // 确认缓存已清空
        {
            let api_endpoints = manager.api_endpoints.read().await;
            assert!(api_endpoints.is_empty());
        }
    }

    fn stress_account(id: u64, token: &str) -> GitHubAccountData {
        GitHubAccountData {
            github_token: token.to_string(),
            token_in_keychain: false,
            user: GitHubUser {
                login: format!("user{id}"),
                id,
                avatar_url: None,
            },
            authenticated_at: 1700000000,
            github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
        }
    }

    fn leaked_memory_backend() -> &'static crate::secrets::MemoryBackend {
        Box::leak(Box::new(crate::secrets::MemoryBackend::new()))
    }

    fn vault_over(
        backend: &'static dyn crate::secrets::SecretBackend,
    ) -> crate::secrets::oauth_tokens::OAuthTokenVault {
        crate::secrets::oauth_tokens::OAuthTokenVault::with_backend("copilot", backend)
    }

    /// Every byte written under `dir` (the config dir, possibly an override).
    fn dir_bytes(dir: &std::path::Path) -> Vec<u8> {
        let mut all = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_file() {
                all.extend(std::fs::read(entry.path()).unwrap());
            }
        }
        all
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
    }

    /// CCS-038: a plaintext v3 store written by an older version is migrated
    /// at load: the token moves to the keychain, the file keeps no token, and
    /// a restart reads it back.
    #[tokio::test]
    async fn plaintext_tokens_migrate_to_the_keychain_at_load() {
        let backend = leaked_memory_backend();
        let temp_dir = tempdir().unwrap();
        std::fs::write(
            temp_dir.path().join("copilot_auth.json"),
            serde_json::json!({
                "version": 3,
                "accounts": { "1": stress_account(1, "gho_plaintext_secret") },
                "default_account_id": "1"
            })
            .to_string(),
        )
        .unwrap();

        let manager = CopilotAuthManager::with_token_vault(
            temp_dir.path().to_path_buf(),
            vault_over(backend),
        );
        assert_eq!(
            manager.accounts.read().await["1"].github_token,
            "gho_plaintext_secret"
        );
        assert!(!contains(
            &dir_bytes(temp_dir.path()),
            "gho_plaintext_secret"
        ));
        let on_disk: serde_json::Value = serde_json::from_slice(
            &std::fs::read(temp_dir.path().join("copilot_auth.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(on_disk["accounts"]["1"]["token_in_keychain"], true);
        assert!(on_disk["keychain_namespace"].is_string());

        let restarted = CopilotAuthManager::with_token_vault(
            temp_dir.path().to_path_buf(),
            vault_over(backend),
        );
        assert_eq!(
            restarted.accounts.read().await["1"].github_token,
            "gho_plaintext_secret"
        );

        // A new sign-in for the same account replaces the stored token.
        restarted
            .accounts
            .write()
            .await
            .insert("1".into(), stress_account(1, "gho_rotated"));
        restarted.save_to_disk().await.unwrap();
        let again = CopilotAuthManager::with_token_vault(
            temp_dir.path().to_path_buf(),
            vault_over(backend),
        );
        assert_eq!(again.accounts.read().await["1"].github_token, "gho_rotated");
        assert!(!contains(&dir_bytes(temp_dir.path()), "gho_rotated"));

        // Removing the account deletes its keychain item.
        again.remove_account("1").await.unwrap();
        let ns = on_disk["keychain_namespace"].as_str().unwrap();
        assert_eq!(
            crate::secrets::SecretBackend::get(backend, &format!("oauth/copilot/{ns}/1")).unwrap(),
            None
        );
    }

    /// CCS-038: without a keychain the token stays in the file (explicit
    /// fallback, warning logged) and still survives a restart.
    #[tokio::test]
    async fn unavailable_keychain_keeps_the_token_in_the_file() {
        static NONE: crate::secrets::UnavailableBackend = crate::secrets::UnavailableBackend;
        let temp_dir = tempdir().unwrap();
        let manager =
            CopilotAuthManager::with_token_vault(temp_dir.path().to_path_buf(), vault_over(&NONE));
        manager
            .accounts
            .write()
            .await
            .insert("1".into(), stress_account(1, "gho_fallback"));
        manager.save_to_disk().await.unwrap();
        let on_disk: serde_json::Value = serde_json::from_slice(
            &std::fs::read(temp_dir.path().join("copilot_auth.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(on_disk["accounts"]["1"]["github_token"], "gho_fallback");
        assert!(on_disk["accounts"]["1"].get("token_in_keychain").is_none());

        let restarted =
            CopilotAuthManager::with_token_vault(temp_dir.path().to_path_buf(), vault_over(&NONE));
        assert_eq!(
            restarted.accounts.read().await["1"].github_token,
            "gho_fallback"
        );
    }

    /// CCS-038: with a config-dir override (any data dir), saving an account
    /// writes no token material under that directory.
    #[tokio::test]
    async fn override_dir_receives_no_token_material() {
        let backend = leaked_memory_backend();
        let override_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::with_token_vault(
            override_dir.path().to_path_buf(),
            vault_over(backend),
        );
        manager
            .add_account_internal(
                "gho_override_secret".into(),
                GitHubUser {
                    login: "octo".into(),
                    id: 7,
                    avatar_url: None,
                },
                DEFAULT_GITHUB_DOMAIN.to_string(),
            )
            .await
            .unwrap();
        assert!(!contains(
            &dir_bytes(override_dir.path()),
            "gho_override_secret"
        ));
    }

    /// CCS-038: a keychain read that fails at load is retried before the next
    /// use; the entry is not lost and no restart is needed.
    #[tokio::test]
    async fn unresolved_token_is_read_again_before_use() {
        struct FailFirstGet {
            inner: crate::secrets::MemoryBackend,
            failures: std::sync::atomic::AtomicUsize,
        }
        impl crate::secrets::SecretBackend for FailFirstGet {
            fn name(&self) -> &'static str {
                "flaky"
            }
            fn get(&self, account: &str) -> Result<Option<String>, crate::secrets::SecretError> {
                use std::sync::atomic::Ordering::SeqCst;
                if self
                    .failures
                    .fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1))
                    .is_ok()
                {
                    return Err(crate::secrets::SecretError::Unavailable("locked".into()));
                }
                self.inner.get(account)
            }
            fn set(&self, account: &str, value: &str) -> Result<(), crate::secrets::SecretError> {
                self.inner.set(account, value)
            }
            fn delete(&self, account: &str) -> Result<(), crate::secrets::SecretError> {
                self.inner.delete(account)
            }
        }
        let backend: &'static FailFirstGet = Box::leak(Box::new(FailFirstGet {
            inner: crate::secrets::MemoryBackend::new(),
            failures: std::sync::atomic::AtomicUsize::new(0),
        }));
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::with_token_vault(
            temp_dir.path().to_path_buf(),
            vault_over(backend),
        );
        manager
            .accounts
            .write()
            .await
            .insert("1".into(), stress_account(1, "gho_locked"));
        manager.save_to_disk().await.unwrap();

        backend
            .failures
            .store(1, std::sync::atomic::Ordering::SeqCst);
        let restarted = CopilotAuthManager::with_token_vault(
            temp_dir.path().to_path_buf(),
            vault_over(backend),
        );
        {
            let accounts = restarted.accounts.read().await;
            assert!(accounts["1"].github_token.is_empty());
            assert!(accounts["1"].token_in_keychain);
        }
        // A save while unresolved keeps pointing at the entry.
        restarted.save_to_disk().await.unwrap();
        restarted.ensure_migration_complete().await.unwrap();
        assert_eq!(
            restarted.accounts.read().await["1"].github_token,
            "gho_locked"
        );
    }

    /// CCS-060: two accounts updated and saved concurrently always leave
    /// both latest tokens on disk (saves are serialized with their snapshot).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_saves_keep_the_latest_token_of_every_account() {
        for _round in 0..5 {
            let temp_dir = tempdir().unwrap();
            let manager = Arc::new(CopilotAuthManager::new(temp_dir.path().to_path_buf()));
            let tasks: Vec<_> = ["1", "2"]
                .into_iter()
                .map(|id| {
                    let manager = Arc::clone(&manager);
                    tokio::spawn(async move {
                        for i in 0..40 {
                            manager.accounts.write().await.insert(
                                id.to_string(),
                                stress_account(id.parse().unwrap(), &format!("gho_{id}_{i}")),
                            );
                            manager.save_to_disk().await.unwrap();
                        }
                    })
                })
                .collect();
            for t in tasks {
                t.await.unwrap();
            }
            // Tokens live in the keychain (CCS-038): read them back through
            // a restarted manager.
            let reloaded = CopilotAuthManager::new(temp_dir.path().to_path_buf());
            let accounts = reloaded.accounts.read().await;
            assert_eq!(accounts["1"].github_token, "gho_1_39");
            assert_eq!(accounts["2"].github_token, "gho_2_39");
            drop(accounts);
            let leftovers: Vec<_> = std::fs::read_dir(temp_dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
                .collect();
            assert!(leftovers.is_empty());
        }
    }

    /// CCS-060: a failed replace keeps the old store and leaves no temp file.
    #[tokio::test]
    async fn failed_store_write_keeps_no_temp_file() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        std::fs::create_dir_all(&manager.storage_path).unwrap();
        assert!(manager.write_store_atomic("{}").is_err());
        assert!(manager.storage_path.is_dir());
        let names: Vec<String> = std::fs::read_dir(temp_dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["copilot_auth.json".to_string()]);
    }

    #[tokio::test]
    async fn test_clear_auth_cleans_memory_even_when_file_removal_fails() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        // Create a directory at storage_path so remove_file fails
        std::fs::create_dir_all(&manager.storage_path).unwrap();

        {
            let mut accounts = manager.accounts.write().await;
            accounts.insert(
                "12345".to_string(),
                GitHubAccountData {
                    github_token: "gho_test".to_string(),
                    token_in_keychain: false,
                    user: GitHubUser {
                        login: "alice".to_string(),
                        id: 12345,
                        avatar_url: None,
                    },
                    authenticated_at: 1700000000,
                    github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
                },
            );
        }
        {
            let mut default_account_id = manager.default_account_id.write().await;
            *default_account_id = Some("12345".to_string());
        }
        {
            let mut api_endpoints = manager.api_endpoints.write().await;
            api_endpoints.insert(
                "12345".to_string(),
                "https://copilot-api.enterprise.example.com".to_string(),
            );
        }

        let result = manager.clear_auth().await;
        // Should still return an error for the file deletion failure
        assert!(result.is_err());

        // But memory state should already be cleaned
        let accounts = manager.accounts.read().await;
        assert!(accounts.is_empty());
        drop(accounts);

        let default_account_id = manager.default_account_id.read().await;
        assert!(default_account_id.is_none());
        drop(default_account_id);

        let api_endpoints = manager.api_endpoints.read().await;
        assert!(api_endpoints.is_empty());
    }

    #[tokio::test]
    async fn test_get_api_endpoint_cache_hit_skips_fetch() {
        // 缓存命中时应直接返回，不发起网络请求
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        let enterprise_endpoint = "https://copilot-api.enterprise.example.com".to_string();
        {
            let mut api_endpoints = manager.api_endpoints.write().await;
            api_endpoints.insert("12345".to_string(), enterprise_endpoint.clone());
        }

        // 即使没有账号数据，缓存命中也应直接返回
        let endpoint = manager.get_api_endpoint("12345").await;
        assert_eq!(endpoint, enterprise_endpoint);
    }

    #[tokio::test]
    async fn test_get_api_endpoint_returns_default_for_unknown_account() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        let endpoint = manager.get_api_endpoint("12345").await;
        assert_eq!(endpoint, copilot_api_base(DEFAULT_GITHUB_DOMAIN));
    }

    #[tokio::test]
    async fn test_fetch_and_cache_endpoint_requires_account() {
        // 账号不存在时 fetch_and_cache_endpoint 应返回 AccountNotFound 错误
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

        let result = manager.fetch_and_cache_endpoint("nonexistent").await;
        assert!(result.is_err());
        match result.unwrap_err() {
            CopilotAuthError::AccountNotFound(id) => assert_eq!(id, "nonexistent"),
            other => panic!("期望 AccountNotFound 错误，实际: {other:?}"),
        }
    }

    #[test]
    fn test_normalize_github_domain() {
        // 基本用法
        assert_eq!(normalize_github_domain("github.com").unwrap(), "github.com");
        assert_eq!(
            normalize_github_domain("company.ghe.com").unwrap(),
            "company.ghe.com"
        );

        // 剥离协议
        assert_eq!(
            normalize_github_domain("https://company.ghe.com").unwrap(),
            "company.ghe.com"
        );
        assert_eq!(
            normalize_github_domain("http://company.ghe.com").unwrap(),
            "company.ghe.com"
        );

        // 小写化
        assert_eq!(normalize_github_domain("GitHub.COM").unwrap(), "github.com");
        assert_eq!(
            normalize_github_domain("Company.GHE.Com").unwrap(),
            "company.ghe.com"
        );

        // 剥离尾斜杠和 path
        assert_eq!(
            normalize_github_domain("company.ghe.com/").unwrap(),
            "company.ghe.com"
        );
        assert_eq!(
            normalize_github_domain("company.ghe.com/api/v3").unwrap(),
            "company.ghe.com"
        );

        // 剥离 query 和 fragment
        assert_eq!(
            normalize_github_domain("company.ghe.com?foo=bar").unwrap(),
            "company.ghe.com"
        );
        assert_eq!(
            normalize_github_domain("company.ghe.com#section").unwrap(),
            "company.ghe.com"
        );

        // 保留端口
        assert_eq!(
            normalize_github_domain("company.ghe.com:8443").unwrap(),
            "company.ghe.com:8443"
        );

        // 拒绝 userinfo
        assert!(normalize_github_domain("user@company.ghe.com").is_err());

        // 拒绝空输入
        assert!(normalize_github_domain("").is_err());
        assert!(normalize_github_domain("   ").is_err());
    }

    #[test]
    fn test_composite_account_id() {
        // github.com 保持原格式（向后兼容）
        assert_eq!(composite_account_id("github.com", 12345), "12345");

        // GHES 使用复合格式
        assert_eq!(
            composite_account_id("company.ghe.com", 12345),
            "company.ghe.com:12345"
        );

        // 不同 GHES 实例，相同 user ID，不冲突
        assert_ne!(
            composite_account_id("a.ghe.com", 1),
            composite_account_id("b.ghe.com", 1)
        );
    }

    #[test]
    fn test_github_account_from_data_ghes_uses_composite_id() {
        let data = GitHubAccountData {
            github_token: "gho_test".to_string(),
            token_in_keychain: false,
            user: GitHubUser {
                login: "testuser".to_string(),
                id: 99999,
                avatar_url: None,
            },
            authenticated_at: 1700000000,
            github_domain: "company.ghe.com".to_string(),
        };

        let account = GitHubAccount::from(&data);
        assert_eq!(account.id, "company.ghe.com:99999");
    }

    // ---- CCS-077 ----

    async fn seed_copilot_token(manager: &CopilotAuthManager, account_id: &str, expires_in: i64) {
        manager.copilot_tokens.write().await.insert(
            account_id.to_string(),
            CopilotToken {
                token: format!("tok-{account_id}"),
                expires_at: chrono::Utc::now().timestamp() + expires_in,
            },
        );
    }

    #[test]
    fn ccs077_slow_down_carries_the_new_interval() {
        let response: GitHubOAuthResponse =
            serde_json::from_str(r#"{"error":"slow_down","interval":20}"#).unwrap();
        let error = device_flow_error(
            response.error.as_deref().unwrap(),
            response.interval,
            response.error_description,
        );
        assert!(matches!(error, CopilotAuthError::SlowDown(20)));
        // The frontend reads the interval from this text.
        assert_eq!(error.to_string(), "slow_down (interval=20)");
        assert!(matches!(
            device_flow_error("authorization_pending", None, None),
            CopilotAuthError::AuthorizationPending
        ));
    }

    /// CCS-077: a device-flow poll stalled on a server that never answers
    /// must not block the proxy's token reads on another task.
    #[tokio::test]
    async fn ccs077_stalled_poll_does_not_block_token_reads() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        seed_copilot_token(&manager, "acct", 3600).await;
        let state = Arc::new(crate::commands::CopilotAuthState(Arc::new(RwLock::new(
            manager,
        ))));

        // Accepts connections and never answers (the TLS handshake stalls).
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((sock, _)) = listener.accept().await {
                held.push(sock);
            }
        });

        let poll_state = state.clone();
        let poll = tokio::spawn(async move {
            crate::commands::poll_copilot_account(
                &poll_state,
                "device-code",
                Some(&format!("127.0.0.1:{port}")),
            )
            .await
        });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(!poll.is_finished(), "the mock poll is still pending");

        // What the forwarder does for every Copilot request.
        let token = tokio::time::timeout(std::time::Duration::from_millis(10), async {
            state
                .0
                .read()
                .await
                .get_valid_token_for_account("acct")
                .await
        })
        .await
        .expect("token read acquired the lock within 10 ms")
        .expect("cached token");
        assert_eq!(token, "tok-acct");
        assert!(!poll.is_finished());
        poll.abort();
        server.abort();
    }

    /// P3-10: once a refresh failed transiently, requests in the backoff
    /// window do not retry it: they use the still-valid cached token or fail
    /// fast without a network call.
    #[tokio::test]
    async fn ccs077_transient_refresh_failure_is_shared_for_the_backoff_window() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        manager
            .accounts
            .write()
            .await
            .insert("acct".to_string(), stress_account(1, "gh-token"));
        manager
            .transient_refresh_failures
            .write()
            .await
            .insert("acct".to_string(), std::time::Instant::now());

        // Expiring soon but still valid: served from the cache.
        seed_copilot_token(&manager, "acct", 30).await;
        let token = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            manager.get_valid_token_for_account("acct"),
        )
        .await
        .expect("no network wait")
        .expect("cached token");
        assert_eq!(token, "tok-acct");

        // Expired: fails fast instead of refreshing again.
        seed_copilot_token(&manager, "acct", -10).await;
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            manager.get_valid_token_for_account("acct"),
        )
        .await
        .expect("no network wait");
        assert!(matches!(
            result,
            Err(CopilotAuthError::CopilotTokenFetchFailed(_))
        ));
    }

    /// B4-08: an upstream 401 drops the cached Copilot token.
    #[tokio::test]
    async fn ccs077_upstream_401_invalidates_the_cached_token() {
        let temp_dir = tempdir().unwrap();
        let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());
        seed_copilot_token(&manager, "acct", 3600).await;
        assert!(!manager.note_upstream_error(Some("acct"), 403, None).await);
        assert!(manager.copilot_tokens.read().await.contains_key("acct"));
        assert!(manager.note_upstream_error(Some("acct"), 401, None).await);
        assert!(!manager.copilot_tokens.read().await.contains_key("acct"));
    }
}

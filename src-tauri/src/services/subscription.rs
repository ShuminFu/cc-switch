//! 官方订阅额度查询服务
//!
//! 读取 CLI 工具的已有 OAuth 凭据，查询官方订阅额度。
//! 第一层：仅读取凭据，不实现登录/刷新。

use crate::provider::UsageErrorKind;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

use std::collections::HashMap;

use crate::config;

// ── 数据类型 ──────────────────────────────────────────────

/// 凭据状态
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialStatus {
    Valid,
    Expired,
    NotFound,
    ParseError,
}

/// 单个限速窗口（如 5小时会话、7天周期）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaTier {
    /// 窗口标识：five_hour, seven_day, seven_day_opus, seven_day_sonnet 等
    pub name: String,
    /// 使用百分比 0–100
    pub utilization: f64,
    /// ISO 8601 重置时间
    pub resets_at: Option<String>,
    /// ZenMux: 已用额度（USD）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_value_usd: Option<f64>,
    /// ZenMux: 窗口上限（USD）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_value_usd: Option<f64>,
}

/// 超额使用信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraUsage {
    pub is_enabled: bool,
    pub monthly_limit: Option<f64>,
    pub used_credits: Option<f64>,
    pub utilization: Option<f64>,
    pub currency: Option<String>,
}

/// 订阅额度查询结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionQuota {
    pub tool: String,
    pub credential_status: CredentialStatus,
    pub credential_message: Option<String>,
    pub success: bool,
    pub tiers: Vec<QuotaTier>,
    pub extra_usage: Option<ExtraUsage>,
    pub error: Option<String>,
    pub queried_at: Option<i64>,
    /// Structured failure class; see [`UsageErrorKind`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<UsageErrorKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
}

impl SubscriptionQuota {
    /// Set the structured failure class (builder style).
    pub(crate) fn with_kind(mut self, kind: UsageErrorKind, http_status: Option<u16>) -> Self {
        self.error_kind = Some(kind);
        self.http_status = http_status;
        self
    }

    pub(crate) fn not_found(tool: &str) -> Self {
        Self {
            tool: tool.to_string(),
            credential_status: CredentialStatus::NotFound,
            credential_message: None,
            success: false,
            tiers: vec![],
            extra_usage: None,
            error: None,
            queried_at: None,
            error_kind: Some(UsageErrorKind::NotConfigured),
            http_status: None,
        }
    }

    /// A failed quota. The kind defaults from the credential status (expired →
    /// auth, not found → not_configured, parse error → parse, otherwise
    /// upstream); refine it with [`Self::with_kind`].
    pub(crate) fn error(tool: &str, status: CredentialStatus, message: String) -> Self {
        let kind = match status {
            CredentialStatus::Expired => UsageErrorKind::Auth,
            CredentialStatus::NotFound => UsageErrorKind::NotConfigured,
            CredentialStatus::ParseError => UsageErrorKind::Parse,
            CredentialStatus::Valid => UsageErrorKind::Upstream,
        };
        Self {
            tool: tool.to_string(),
            credential_status: status,
            credential_message: Some(message.clone()),
            success: false,
            tiers: vec![],
            extra_usage: None,
            error: Some(message),
            queried_at: Some(now_millis()),
            error_kind: Some(kind),
            http_status: None,
        }
    }
}

// ── macOS Keychain 读取 ──────────────────────────────────

/// `security -w` 在钥匙串条目 ACL 不信任 /usr/bin/security 或钥匙串锁定时
/// 会阻塞在 SecurityAgent 弹窗上；超过此时间即杀掉子进程。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const KEYCHAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// 钥匙串读取超时且没有凭据文件可回退时返回的确定性错误。
pub(crate) const KEYCHAIN_TIMEOUT_MESSAGE: &str =
    "Keychain access timed out - allow CC Switch in Keychain Access";

/// 一次钥匙串读取的结果
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
enum KeychainRead {
    /// 读到非空内容
    Found(String),
    /// 无此条目 / 命令失败 / 非 macOS
    Missing,
    /// 超时（子进程已被杀掉）
    TimedOut,
}

/// 在阻塞线程上运行钥匙串程序，带超时杀进程。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
async fn read_keychain_secret(
    program: String,
    args: Vec<String>,
    timeout: std::time::Duration,
) -> KeychainRead {
    tokio::task::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(&program);
        cmd.args(&args);
        match crate::process_util::output_with_deadline(&mut cmd, timeout) {
            Ok(output) if output.status.success() => String::from_utf8(output.stdout)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(KeychainRead::Found)
                .unwrap_or(KeychainRead::Missing),
            Ok(_) | Err(crate::process_util::DeadlineError::Io(_)) => KeychainRead::Missing,
            Err(crate::process_util::DeadlineError::TimedOut) => KeychainRead::TimedOut,
        }
    })
    .await
    .unwrap_or(KeychainRead::Missing)
}

/// 按服务查询 macOS 钥匙串。超时过一次的服务在本次会话内不再重试，
/// 避免每次后台轮询都弹出授权框、再占住一个线程。
async fn keychain_lookup(service: &'static str, args: &[&str]) -> KeychainRead {
    #[cfg(target_os = "macos")]
    {
        use std::sync::Mutex;
        static TIMED_OUT: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

        if TIMED_OUT
            .lock()
            .map(|v| v.contains(&service))
            .unwrap_or(false)
        {
            return KeychainRead::TimedOut;
        }
        let result = read_keychain_secret(
            "security".to_string(),
            args.iter().map(|s| s.to_string()).collect(),
            KEYCHAIN_TIMEOUT,
        )
        .await;
        if result == KeychainRead::TimedOut {
            log::warn!("Keychain read for {service} timed out; skipping keychain for this session");
            if let Ok(mut v) = TIMED_OUT.lock() {
                v.push(service);
            }
        }
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, args);
        KeychainRead::Missing
    }
}

/// 钥匙串优先、文件回退的凭据读取。
///
/// 钥匙串超时时：有凭据文件则用文件，否则返回 `timed_out()` 给出的确定性错误。
async fn read_with_keychain_fallback<T>(
    keychain: impl std::future::Future<Output = KeychainRead>,
    parse: impl FnOnce(&str) -> T,
    file_exists: bool,
    read_file: impl FnOnce() -> T,
    timed_out: impl FnOnce() -> T,
) -> T {
    match keychain.await {
        KeychainRead::Found(content) => parse(&content),
        KeychainRead::Missing => read_file(),
        KeychainRead::TimedOut if file_exists => read_file(),
        KeychainRead::TimedOut => timed_out(),
    }
}

// ── Claude 凭据读取 ──────────────────────────────────────

/// Claude OAuth 凭据文件中的嵌套结构
#[derive(Deserialize)]
struct ClaudeOAuthEntry {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
    #[serde(rename = "expiresAt")]
    expires_at: Option<serde_json::Value>,
}

/// 读取 Claude OAuth 凭据
///
/// 按优先级尝试以下来源：
/// 1. macOS Keychain (service: "Claude Code-credentials")
/// 2. 凭据文件 ~/.claude/.credentials.json
///
/// JSON 格式（两种 key 都兼容）：
/// {"claudeAiOauth": {"accessToken": "...", "expiresAt": ...}}
/// {"claude.ai_oauth": {"accessToken": "...", "expiresAt": ...}}
async fn read_claude_credentials() -> (Option<String>, CredentialStatus, Option<String>) {
    read_with_keychain_fallback(
        keychain_lookup(
            "claude",
            &[
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ],
        ),
        parse_claude_credentials_json,
        claude_credentials_file_path().exists(),
        read_claude_credentials_from_file,
        || {
            (
                None,
                CredentialStatus::ParseError,
                Some(KEYCHAIN_TIMEOUT_MESSAGE.to_string()),
            )
        },
    )
    .await
}

fn claude_credentials_file_path() -> std::path::PathBuf {
    config::get_claude_config_dir().join(".credentials.json")
}

/// 从文件读取 Claude 凭据
fn read_claude_credentials_from_file() -> (Option<String>, CredentialStatus, Option<String>) {
    let cred_path = claude_credentials_file_path();

    if !cred_path.exists() {
        return (None, CredentialStatus::NotFound, None);
    }

    let content = match std::fs::read_to_string(&cred_path) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to read credentials file: {e}")),
            );
        }
    };

    parse_claude_credentials_json(&content)
}

/// 解析 Claude 凭据 JSON（Keychain 和文件共用）
fn parse_claude_credentials_json(
    content: &str,
) -> (Option<String>, CredentialStatus, Option<String>) {
    let parsed: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse credentials JSON: {e}")),
            );
        }
    };

    // 兼容两种 key 名
    let entry_value = parsed
        .get("claudeAiOauth")
        .or_else(|| parsed.get("claude.ai_oauth"));

    let entry_value = match entry_value {
        Some(v) => v,
        None => {
            return (
                None,
                CredentialStatus::ParseError,
                Some("No OAuth entry found in credentials".to_string()),
            );
        }
    };

    let entry: ClaudeOAuthEntry = match serde_json::from_value(entry_value.clone()) {
        Ok(e) => e,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse OAuth entry: {e}")),
            );
        }
    };

    let access_token = match entry.access_token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return (
                None,
                CredentialStatus::ParseError,
                Some("accessToken is empty or missing".to_string()),
            );
        }
    };

    // 检查 token 是否过期
    if let Some(expires_at) = entry.expires_at {
        if is_token_expired(&expires_at) {
            return (
                Some(access_token),
                CredentialStatus::Expired,
                Some("OAuth token has expired".to_string()),
            );
        }
    }

    (Some(access_token), CredentialStatus::Valid, None)
}

/// 判断 token 是否过期，兼容 Unix 时间戳（秒/毫秒）和 ISO 字符串
fn is_token_expired(expires_at: &serde_json::Value) -> bool {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    match expires_at {
        serde_json::Value::Number(n) => {
            if let Some(ts) = n.as_u64() {
                // 区分秒和毫秒（毫秒级时间戳大于 1e12）
                let ts_secs = if ts > 1_000_000_000_000 {
                    ts / 1000
                } else {
                    ts
                };
                ts_secs < now_secs
            } else {
                false
            }
        }
        serde_json::Value::String(s) => {
            // 尝试解析 ISO 8601 格式
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                (dt.timestamp() as u64) < now_secs
            } else if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
            {
                (dt.and_utc().timestamp() as u64) < now_secs
            } else {
                false // 无法解析时不视为过期
            }
        }
        _ => false,
    }
}

// ── Claude API 查询 ──────────────────────────────────────

/// Claude OAuth 用量 API 响应中的单个窗口
#[derive(Deserialize)]
struct ApiUsageWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

/// Claude OAuth 用量 API 响应中的超额用量
#[derive(Deserialize)]
struct ApiExtraUsage {
    is_enabled: Option<bool>,
    monthly_limit: Option<f64>,
    used_credits: Option<f64>,
    utilization: Option<f64>,
    currency: Option<String>,
}

/// 已知的 Claude 用量窗口名称。`QuotaTier::name` 会是其中之一。
pub const TIER_FIVE_HOUR: &str = "five_hour";
pub const TIER_SEVEN_DAY: &str = "seven_day";
pub const TIER_SEVEN_DAY_OPUS: &str = "seven_day_opus";
pub const TIER_SEVEN_DAY_SONNET: &str = "seven_day_sonnet";

/// Coding Plan（Kimi / MiniMax）的周窗口 tier 名。与 `coding_plan::query_*`
/// 写入、tray 渲染、commands::provider 扁平化三处共用同一标识。
pub const TIER_WEEKLY_LIMIT: &str = "weekly_limit";

/// 月窗口 tier 名。火山方舟 Agent Plan / Coding Plan 有 5h / 周 / 月 三个展示
/// 窗口（Kimi / MiniMax 只有 5h + 周），月窗口共用此标识；前端 `TIER_I18N_KEYS`
/// 映射到 `subscription.monthly`。
pub const TIER_MONTHLY: &str = "monthly";

/// Codex 免费方案的 30 天（月）滚动窗口 tier 名。付费方案的次要窗口是 7 天
/// (`seven_day`)，免费方案则是 30 天。由 `window_seconds_to_tier_name` 产出、
/// tray 的月分组渲染、前端 `TIER_I18N_KEYS` 映射到 `subscription.thirtyDay`
/// 三处共用同一标识。见 #3651。
pub const TIER_THIRTY_DAY: &str = "30_day";

/// Gemini 用量分组名称（按模型而非时间窗口）。`classify_gemini_model` 输出。
pub const TIER_GEMINI_PRO: &str = "gemini_pro";
pub const TIER_GEMINI_FLASH: &str = "gemini_flash";
pub const TIER_GEMINI_FLASH_LITE: &str = "gemini_flash_lite";

const KNOWN_TIERS: &[&str] = &[
    TIER_FIVE_HOUR,
    TIER_SEVEN_DAY,
    TIER_SEVEN_DAY_OPUS,
    TIER_SEVEN_DAY_SONNET,
];

/// 查询 Claude 官方订阅额度
///
/// 瞬时传输失败（网络/超时/读体中断）返回 `Err`（前端 reject → retry + 保留上次
/// 成功值）；确定性失败（鉴权/非 2xx/响应体非法 JSON）返回 `Ok(success:false)`。
/// codex/gemini 两个查询函数遵守同一约定。
async fn query_claude_quota(access_token: &str) -> Result<SubscriptionQuota, String> {
    query_claude_quota_at(CLAUDE_USAGE_URL, access_token).await
}

const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

/// [`query_claude_quota`] against `url` (the real endpoint, or a test server).
async fn query_claude_quota_at(url: &str, access_token: &str) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();

    let resp = client
        .get(url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error: {e}")),
    };

    let status = resp.status();

    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(SubscriptionQuota::error(
            "claude",
            CredentialStatus::Expired,
            format!("Authentication failed (HTTP {status}). Please re-login with Claude CLI."),
        )
        .with_kind(UsageErrorKind::Auth, Some(status.as_u16())));
    }

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Ok(SubscriptionQuota::error(
            "claude",
            CredentialStatus::Valid,
            format!("API error (HTTP {status}): {body}"),
        )
        .with_kind(
            UsageErrorKind::from_http_status(status.as_u16()),
            Some(status.as_u16()),
        ));
    }

    // 先 bytes() 再解析：读体失败（超时/连接中断）是瞬时 → Err；拿到完整响应体
    // 后解析失败才是确定性。reqwest 的 json() 把读体错误也包成 decode，无法区分。
    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read API response: {e}")),
    };
    let body: serde_json::Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(e) => {
            return Ok(SubscriptionQuota::error(
                "claude",
                CredentialStatus::Valid,
                format!("Failed to parse API response: {e}"),
            )
            .with_kind(UsageErrorKind::Parse, None));
        }
    };

    Ok(parse_claude_usage(&body))
}

/// Map a Claude OAuth usage response body to a successful quota.
fn parse_claude_usage(body: &serde_json::Value) -> SubscriptionQuota {
    // 解析已知的 tier 窗口
    let mut tiers = Vec::new();
    for &tier_name in KNOWN_TIERS {
        if let Some(window) = body.get(tier_name) {
            if let Ok(w) = serde_json::from_value::<ApiUsageWindow>(window.clone()) {
                if let Some(util) = w.utilization {
                    tiers.push(QuotaTier {
                        name: tier_name.to_string(),
                        utilization: util,
                        resets_at: w.resets_at,
                        used_value_usd: None,
                        max_value_usd: None,
                    });
                }
            }
        }
    }

    // 也解析未知窗口（API 可能返回新的窗口类型）
    if let Some(obj) = body.as_object() {
        for (key, value) in obj {
            if key == "extra_usage" || KNOWN_TIERS.contains(&key.as_str()) {
                continue;
            }
            if let Ok(w) = serde_json::from_value::<ApiUsageWindow>(value.clone()) {
                if let Some(util) = w.utilization {
                    tiers.push(QuotaTier {
                        name: key.clone(),
                        utilization: util,
                        resets_at: w.resets_at,
                        used_value_usd: None,
                        max_value_usd: None,
                    });
                }
            }
        }
    }

    // 解析超额使用
    let extra_usage = body.get("extra_usage").and_then(|v| {
        serde_json::from_value::<ApiExtraUsage>(v.clone())
            .ok()
            .map(|e| ExtraUsage {
                is_enabled: e.is_enabled.unwrap_or(false),
                monthly_limit: e.monthly_limit,
                used_credits: e.used_credits,
                utilization: e.utilization,
                currency: e.currency,
            })
    });

    SubscriptionQuota {
        tool: "claude".to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers,
        extra_usage,
        error: None,
        queried_at: Some(now_millis()),
        error_kind: None,
        http_status: None,
    }
}

// ── Codex 凭据读取 ──────────────────────────────────────

#[derive(Deserialize)]
struct CodexAuthJson {
    auth_mode: Option<String>,
    tokens: Option<CodexTokens>,
    last_refresh: Option<String>,
}

#[derive(Deserialize)]
struct CodexTokens {
    access_token: Option<String>,
    account_id: Option<String>,
}

/// (access_token, account_id, status, message)
type CodexCredentials = (
    Option<String>,
    Option<String>,
    CredentialStatus,
    Option<String>,
);

/// 读取 Codex OAuth 凭据
///
/// 按优先级尝试以下来源：
/// 1. macOS Keychain (service: "Codex Auth")
/// 2. 凭据文件 ~/.codex/auth.json
///
/// 仅 auth_mode == "chatgpt" (OAuth) 时有效，API key 模式不支持用量查询。
async fn read_codex_credentials() -> CodexCredentials {
    read_with_keychain_fallback(
        keychain_lookup(
            "codex",
            &["find-generic-password", "-s", "Codex Auth", "-w"],
        ),
        parse_codex_credentials_json,
        crate::codex_config::get_codex_auth_path().exists(),
        read_codex_credentials_from_file,
        || {
            (
                None,
                None,
                CredentialStatus::ParseError,
                Some(KEYCHAIN_TIMEOUT_MESSAGE.to_string()),
            )
        },
    )
    .await
}

/// 从文件读取 Codex 凭据
fn read_codex_credentials_from_file() -> CodexCredentials {
    let auth_path = crate::codex_config::get_codex_auth_path();

    if !auth_path.exists() {
        return (None, None, CredentialStatus::NotFound, None);
    }

    let content = match std::fs::read_to_string(&auth_path) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to read Codex auth file: {e}")),
            );
        }
    };

    parse_codex_credentials_json(&content)
}

/// 解析 Codex 凭据 JSON（Keychain 和文件共用）
fn parse_codex_credentials_json(content: &str) -> CodexCredentials {
    let auth: CodexAuthJson = match serde_json::from_str(content) {
        Ok(a) => a,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse Codex auth JSON: {e}")),
            );
        }
    };

    // 仅 OAuth 模式有用量数据
    if auth.auth_mode.as_deref() != Some("chatgpt") {
        return (
            None,
            None,
            CredentialStatus::NotFound,
            Some("Codex not using OAuth mode".to_string()),
        );
    }

    let tokens = match auth.tokens {
        Some(t) => t,
        None => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some("No tokens in Codex auth".to_string()),
            );
        }
    };

    let access_token = match tokens.access_token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some("access_token is empty or missing".to_string()),
            );
        }
    };

    // 检查 token 是否可能过期（距上次刷新 > 8 天）
    if let Some(ref last_refresh) = auth.last_refresh {
        if is_codex_token_stale(last_refresh) {
            return (
                Some(access_token),
                tokens.account_id,
                CredentialStatus::Expired,
                Some("Codex token may be stale (>8 days since last refresh)".to_string()),
            );
        }
    }

    (
        Some(access_token),
        tokens.account_id,
        CredentialStatus::Valid,
        None,
    )
}

/// 判断 Codex token 是否可能过期（Codex CLI 在 >8 天时自动刷新）
fn is_codex_token_stale(last_refresh: &str) -> bool {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(last_refresh) {
        let age_secs = now_secs.saturating_sub(dt.timestamp() as u64);
        age_secs > 8 * 24 * 3600
    } else {
        false
    }
}

// ── Codex API 查询 ──────────────────────────────────────

#[derive(Deserialize)]
struct CodexRateLimitWindow {
    used_percent: Option<f64>,
    limit_window_seconds: Option<i64>,
    reset_at: Option<i64>,
}

#[derive(Deserialize)]
struct CodexRateLimit {
    primary_window: Option<CodexRateLimitWindow>,
    secondary_window: Option<CodexRateLimitWindow>,
}

#[derive(Deserialize)]
struct CodexUsageResponse {
    rate_limit: Option<CodexRateLimit>,
}

/// 根据窗口秒数映射到 tier 名称（与 Claude 的命名兼容以复用前端 i18n）
fn window_seconds_to_tier_name(secs: i64) -> String {
    match secs {
        18000 => TIER_FIVE_HOUR.to_string(),
        604800 => TIER_SEVEN_DAY.to_string(),
        // Codex 免费方案的 30 天窗口。显式映射到常量，与 tray 月分组、前端
        // TIER_I18N_KEYS 保持同一标识（否则动态回退虽也得到 "30_day"，但字符串
        // 分散在多处、易和托盘/前端白名单脱节）。见 #3651。
        2_592_000 => TIER_THIRTY_DAY.to_string(),
        s => {
            let hours = s / 3600;
            if hours >= 24 {
                format!("{}_day", hours / 24)
            } else {
                format!("{}_hour", hours)
            }
        }
    }
}

/// Unix 时间戳（秒）转 ISO 8601 字符串
fn unix_ts_to_iso(ts: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339())
}

/// 查询 Codex / ChatGPT 反代订阅额度
///
/// 参数化 `tool_label` 和 `expired_message` 让该函数可被两个调用点共用：
/// - `"codex"` + "Please re-login with Codex CLI."（CLI 凭据路径）
/// - `"codex_oauth"` + "Please re-login via cc-switch."（cc-switch 自管 OAuth 路径）
pub(crate) async fn query_codex_quota(
    access_token: &str,
    account_id: Option<&str>,
    tool_label: &str,
    expired_message: &str,
) -> Result<SubscriptionQuota, String> {
    query_codex_quota_at(
        CODEX_USAGE_URL,
        access_token,
        account_id,
        tool_label,
        expired_message,
    )
    .await
}

const CODEX_USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";

/// [`query_codex_quota`] against `url` (the real endpoint, or a test server).
async fn query_codex_quota_at(
    url: &str,
    access_token: &str,
    account_id: Option<&str>,
    tool_label: &str,
    expired_message: &str,
) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();

    let mut req = client
        .get(url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("User-Agent", "codex-cli")
        .header("Accept", "application/json");

    if let Some(id) = account_id {
        req = req.header("ChatGPT-Account-Id", id);
    }

    let resp = match req.timeout(std::time::Duration::from_secs(15)).send().await {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error: {e}")),
    };

    let status = resp.status();

    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Expired,
            format!("{expired_message} (HTTP {status})"),
        )
        .with_kind(UsageErrorKind::Auth, Some(status.as_u16())));
    }

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Ok(SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Valid,
            format!("API error (HTTP {status}): {body}"),
        )
        .with_kind(
            UsageErrorKind::from_http_status(status.as_u16()),
            Some(status.as_u16()),
        ));
    }

    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read API response: {e}")),
    };
    let body: CodexUsageResponse = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(e) => {
            return Ok(SubscriptionQuota::error(
                tool_label,
                CredentialStatus::Valid,
                format!("Failed to parse API response: {e}"),
            )
            .with_kind(UsageErrorKind::Parse, None));
        }
    };

    Ok(parse_codex_usage(body, tool_label))
}

/// Map a Codex usage response to a successful quota labelled `tool_label`.
fn parse_codex_usage(body: CodexUsageResponse, tool_label: &str) -> SubscriptionQuota {
    let mut tiers = Vec::new();

    if let Some(rate_limit) = body.rate_limit {
        for window in [rate_limit.primary_window, rate_limit.secondary_window]
            .into_iter()
            .flatten()
        {
            if let Some(used) = window.used_percent {
                tiers.push(QuotaTier {
                    name: window
                        .limit_window_seconds
                        .map(window_seconds_to_tier_name)
                        .unwrap_or_else(|| "unknown".to_string()),
                    utilization: used,
                    resets_at: window.reset_at.and_then(unix_ts_to_iso),
                    used_value_usd: None,
                    max_value_usd: None,
                });
            }
        }
    }

    SubscriptionQuota {
        tool: tool_label.to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers,
        extra_usage: None,
        error: None,
        queried_at: Some(now_millis()),
        error_kind: None,
        http_status: None,
    }
}

// ── Gemini 凭据读取 ──────────────────────────────────────

/// Gemini OAuth 凭据文件格式（~/.gemini/oauth_creds.json）
#[derive(Deserialize)]
struct GeminiOAuthCredsFile {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expiry_date: Option<i64>, // 毫秒时间戳
}

/// (access_token, refresh_token, status, message)
type GeminiCredentials = (
    Option<String>,
    Option<String>,
    CredentialStatus,
    Option<String>,
);

/// 读取 Gemini OAuth 凭据
///
/// 按优先级尝试以下来源：
/// 1. macOS Keychain (service: "gemini-cli-oauth", account: "main-account")
/// 2. 凭据文件 ~/.gemini/oauth_creds.json（遗留格式）
///
/// 仅 OAuth 认证模式（`oauth-personal`）有效；API key 模式无法查询官方用量。
async fn read_gemini_credentials() -> GeminiCredentials {
    read_with_keychain_fallback(
        keychain_lookup(
            "gemini",
            &[
                "find-generic-password",
                "-s",
                "gemini-cli-oauth",
                "-a",
                "main-account",
                "-w",
            ],
        ),
        parse_gemini_keychain_json,
        gemini_credentials_file_path().exists(),
        read_gemini_credentials_from_file,
        || {
            (
                None,
                None,
                CredentialStatus::ParseError,
                Some(KEYCHAIN_TIMEOUT_MESSAGE.to_string()),
            )
        },
    )
    .await
}

fn gemini_credentials_file_path() -> std::path::PathBuf {
    crate::gemini_config::get_gemini_dir().join("oauth_creds.json")
}

/// 解析 Keychain 格式的 Gemini 凭据
///
/// Keychain 格式（keytar）：
/// ```json
/// { "token": { "accessToken": "...", "refreshToken": "...", "expiresAt": 1234 }, "updatedAt": ... }
/// ```
fn parse_gemini_keychain_json(content: &str) -> GeminiCredentials {
    let parsed: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse Gemini keychain JSON: {e}")),
            )
        }
    };

    let token = match parsed.get("token") {
        Some(t) => t,
        None => {
            // Keychain 中可能是扁平格式，尝试文件格式解析
            return parse_gemini_file_json(content);
        }
    };

    let access_token = token
        .get("accessToken")
        .and_then(|v| v.as_str())
        .map(String::from);
    let refresh_token = token
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .map(String::from);
    let expires_at = token.get("expiresAt").and_then(|v| v.as_i64());

    match access_token {
        Some(at) if !at.is_empty() => {
            // expiresAt 是毫秒时间戳
            if let Some(exp_ms) = expires_at {
                if exp_ms < now_millis() {
                    return (
                        Some(at),
                        refresh_token,
                        CredentialStatus::Expired,
                        Some("Gemini access token has expired".to_string()),
                    );
                }
            }
            (Some(at), refresh_token, CredentialStatus::Valid, None)
        }
        _ => (
            None,
            refresh_token,
            CredentialStatus::ParseError,
            Some("accessToken is empty or missing".to_string()),
        ),
    }
}

/// 从文件读取 Gemini 凭据
fn read_gemini_credentials_from_file() -> GeminiCredentials {
    let cred_path = gemini_credentials_file_path();
    if !cred_path.exists() {
        return (None, None, CredentialStatus::NotFound, None);
    }

    let content = match std::fs::read_to_string(&cred_path) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to read Gemini credentials: {e}")),
            )
        }
    };

    parse_gemini_file_json(&content)
}

/// 解析文件格式的 Gemini 凭据
///
/// 文件格式（oauth_creds.json）：
/// ```json
/// { "access_token": "...", "refresh_token": "...", "expiry_date": 1234 }
/// ```
fn parse_gemini_file_json(content: &str) -> GeminiCredentials {
    let creds: GeminiOAuthCredsFile = match serde_json::from_str(content) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse Gemini credentials: {e}")),
            )
        }
    };

    let access_token = match creds.access_token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return (
                None,
                creds.refresh_token,
                CredentialStatus::ParseError,
                Some("access_token is empty or missing".to_string()),
            )
        }
    };

    // expiry_date 是毫秒时间戳
    if let Some(exp_ms) = creds.expiry_date {
        if exp_ms < now_millis() {
            return (
                Some(access_token),
                creds.refresh_token,
                CredentialStatus::Expired,
                Some("Gemini access token has expired".to_string()),
            );
        }
    }

    (
        Some(access_token),
        creds.refresh_token,
        CredentialStatus::Valid,
        None,
    )
}

// ── Gemini Token 刷新 ──────────────────────────────────────

/// Gemini OAuth Client 凭据（公开值，来自 Gemini CLI 源码 google-gemini/gemini-cli）
const GEMINI_OAUTH_CLIENT_ID: &str =
    "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com";
const GEMINI_OAUTH_CLIENT_SECRET: &str = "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";

/// 使用 refresh_token 刷新 Gemini access token
///
/// Google OAuth access_token 仅有 ~1h 有效期，需要定期用 refresh_token 刷新。
/// refresh_token 本身不过期（除非用户撤销授权）。
async fn refresh_gemini_token(refresh_token: &str) -> Option<String> {
    let client = crate::proxy::http_client::get();

    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", GEMINI_OAUTH_CLIENT_ID),
            ("client_secret", GEMINI_OAUTH_CLIENT_SECRET),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let body: serde_json::Value = resp.json().await.ok()?;
    body.get("access_token")?.as_str().map(String::from)
}

// ── Gemini API 查询 ──────────────────────────────────────

/// loadCodeAssist 响应
#[derive(Deserialize)]
struct GeminiLoadCodeAssistResponse {
    #[serde(rename = "cloudaicompanionProject")]
    cloudaicompanion_project: Option<serde_json::Value>,
}

/// 配额 bucket
#[derive(Deserialize)]
struct GeminiBucketInfo {
    #[serde(rename = "remainingFraction")]
    remaining_fraction: Option<f64>,
    #[serde(rename = "resetTime")]
    reset_time: Option<String>,
    #[serde(rename = "modelId")]
    model_id: Option<String>,
}

/// retrieveUserQuota 响应
#[derive(Deserialize)]
struct GeminiQuotaResponse {
    buckets: Option<Vec<GeminiBucketInfo>>,
}

/// 从 loadCodeAssist 响应中提取项目 ID
fn extract_project_id(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Object(obj) => obj
            .get("id")
            .or_else(|| obj.get("projectId"))
            .and_then(|v| v.as_str())
            .map(String::from),
        _ => None,
    }
}

/// 将 Gemini 模型 ID 分类为 Pro / Flash / Flash Lite
fn classify_gemini_model(model_id: &str) -> &str {
    if model_id.contains("flash-lite") {
        TIER_GEMINI_FLASH_LITE
    } else if model_id.contains("flash") {
        TIER_GEMINI_FLASH
    } else if model_id.contains("pro") {
        TIER_GEMINI_PRO
    } else {
        model_id
    }
}

/// 查询 Gemini 官方订阅额度
///
/// 两步 API 调用：
/// 1. loadCodeAssist → 获取 cloudaicompanionProject
/// 2. retrieveUserQuota → 获取按模型分桶的配额数据
async fn query_gemini_quota(access_token: &str) -> Result<SubscriptionQuota, String> {
    query_gemini_quota_at(GEMINI_CODE_ASSIST_BASE_URL, access_token).await
}

const GEMINI_CODE_ASSIST_BASE_URL: &str = "https://cloudcode-pa.googleapis.com";

/// [`query_gemini_quota`] against `base_url` (the real host, or a test server).
async fn query_gemini_quota_at(
    base_url: &str,
    access_token: &str,
) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();

    // ── Step 1: loadCodeAssist 获取项目 ID ──
    let load_resp = client
        .post(format!("{base_url}/v1internal:loadCodeAssist"))
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "metadata": {
                "ideType": "GEMINI_CLI",
                "pluginType": "GEMINI"
            }
        }))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;

    let load_resp = match load_resp {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error (loadCodeAssist): {e}")),
    };

    let load_status = load_resp.status();
    if load_status == reqwest::StatusCode::UNAUTHORIZED
        || load_status == reqwest::StatusCode::FORBIDDEN
    {
        return Ok(SubscriptionQuota::error(
            "gemini",
            CredentialStatus::Expired,
            format!("Authentication failed (HTTP {load_status}). Please re-login with Gemini CLI."),
        )
        .with_kind(UsageErrorKind::Auth, Some(load_status.as_u16())));
    }
    if !load_status.is_success() {
        let body = load_resp.text().await.unwrap_or_default();
        return Ok(SubscriptionQuota::error(
            "gemini",
            CredentialStatus::Valid,
            format!("loadCodeAssist failed (HTTP {load_status}): {body}"),
        )
        .with_kind(
            UsageErrorKind::from_http_status(load_status.as_u16()),
            Some(load_status.as_u16()),
        ));
    }

    let load_raw = match load_resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read loadCodeAssist response: {e}")),
    };
    let load_body: GeminiLoadCodeAssistResponse = match serde_json::from_slice(&load_raw) {
        Ok(v) => v,
        Err(e) => {
            return Ok(SubscriptionQuota::error(
                "gemini",
                CredentialStatus::Valid,
                format!("Failed to parse loadCodeAssist response: {e}"),
            )
            .with_kind(UsageErrorKind::Parse, None));
        }
    };

    let project_id = load_body
        .cloudaicompanion_project
        .as_ref()
        .and_then(extract_project_id);

    // ── Step 2: retrieveUserQuota 获取配额 ──
    let mut quota_body = serde_json::json!({});
    if let Some(ref pid) = project_id {
        quota_body["project"] = serde_json::Value::String(pid.clone());
    }

    let quota_resp = client
        .post(format!("{base_url}/v1internal:retrieveUserQuota"))
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Content-Type", "application/json")
        .json(&quota_body)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;

    let quota_resp = match quota_resp {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error (retrieveUserQuota): {e}")),
    };

    let quota_status = quota_resp.status();
    if quota_status == reqwest::StatusCode::UNAUTHORIZED
        || quota_status == reqwest::StatusCode::FORBIDDEN
    {
        return Ok(SubscriptionQuota::error(
            "gemini",
            CredentialStatus::Expired,
            format!("Authentication failed (HTTP {quota_status})."),
        )
        .with_kind(UsageErrorKind::Auth, Some(quota_status.as_u16())));
    }
    if !quota_status.is_success() {
        let body = quota_resp.text().await.unwrap_or_default();
        return Ok(SubscriptionQuota::error(
            "gemini",
            CredentialStatus::Valid,
            format!("retrieveUserQuota failed (HTTP {quota_status}): {body}"),
        )
        .with_kind(
            UsageErrorKind::from_http_status(quota_status.as_u16()),
            Some(quota_status.as_u16()),
        ));
    }

    let quota_raw = match quota_resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read quota response: {e}")),
    };
    let quota_data: GeminiQuotaResponse = match serde_json::from_slice(&quota_raw) {
        Ok(v) => v,
        Err(e) => {
            return Ok(SubscriptionQuota::error(
                "gemini",
                CredentialStatus::Valid,
                format!("Failed to parse quota response: {e}"),
            )
            .with_kind(UsageErrorKind::Parse, None));
        }
    };

    Ok(SubscriptionQuota {
        tool: "gemini".to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers: aggregate_gemini_buckets(quota_data.buckets.unwrap_or_default()),
        extra_usage: None,
        error: None,
        queried_at: Some(now_millis()),
        error_kind: None,
        http_status: None,
    })
}

/// 按模型分类汇总 bucket：每类取最低 remainingFraction，按 Pro / Flash /
/// Flash Lite / 其他排序，转换为已用百分比。
fn aggregate_gemini_buckets(buckets: Vec<GeminiBucketInfo>) -> Vec<QuotaTier> {
    let mut category_map: HashMap<String, (f64, Option<String>)> = HashMap::new();

    for bucket in buckets {
        let model_id = bucket.model_id.as_deref().unwrap_or("unknown");
        let category = classify_gemini_model(model_id).to_string();
        let remaining = bucket.remaining_fraction.unwrap_or(1.0).clamp(0.0, 1.0);

        let entry = category_map
            .entry(category)
            .or_insert((remaining, bucket.reset_time.clone()));
        if remaining < entry.0 {
            entry.0 = remaining;
            if bucket.reset_time.is_some() {
                entry.1.clone_from(&bucket.reset_time);
            }
        }
    }

    // 转换为 tiers（remainingFraction → utilization: 已用百分比）
    let sort_order = |name: &str| -> usize {
        match name {
            TIER_GEMINI_PRO => 0,
            TIER_GEMINI_FLASH => 1,
            TIER_GEMINI_FLASH_LITE => 2,
            _ => 3,
        }
    };

    let mut tiers: Vec<QuotaTier> = category_map
        .into_iter()
        .map(|(name, (remaining, reset_time))| QuotaTier {
            name,
            utilization: (1.0 - remaining) * 100.0,
            resets_at: reset_time,
            used_value_usd: None,
            max_value_usd: None,
        })
        .collect();

    tiers.sort_by_key(|t| sort_order(&t.name));
    tiers
}

// ── 入口函数 ──────────────────────────────────────────────

/// 查询指定 CLI 工具的官方订阅额度
///
/// 瞬时传输失败以 `Err` 传播（前端 reject → retry + 保留上次成功值）。Expired
/// 分支的"过期也试一把"重试同样用 `?` 传播瞬时错误——不能折叠成"已过期"，
/// 否则一次网络抖动会被误报成确定性的凭据过期。
pub async fn get_subscription_quota(tool: &str) -> Result<SubscriptionQuota, String> {
    match tool {
        "claude" => {
            let (token, status, message) = read_claude_credentials().await;

            match status {
                CredentialStatus::NotFound => Ok(SubscriptionQuota::not_found("claude")),
                CredentialStatus::ParseError => Ok(SubscriptionQuota::error(
                    "claude",
                    CredentialStatus::ParseError,
                    message.unwrap_or_else(|| "Failed to parse credentials".to_string()),
                )),
                CredentialStatus::Expired => {
                    // 即使过期也尝试调用 API（token 可能实际上仍有效）
                    if let Some(token) = token {
                        let result = query_claude_quota(&token).await?;
                        if result.success {
                            return Ok(result);
                        }
                    }
                    Ok(SubscriptionQuota::error(
                        "claude",
                        CredentialStatus::Expired,
                        message.unwrap_or_else(|| "OAuth token has expired".to_string()),
                    ))
                }
                CredentialStatus::Valid => {
                    let token = token.expect("token must be Some when status is Valid");
                    query_claude_quota(&token).await
                }
            }
        }
        "codex" => {
            let (token, account_id, status, message) = read_codex_credentials().await;

            match status {
                CredentialStatus::NotFound => Ok(SubscriptionQuota::not_found("codex")),
                CredentialStatus::ParseError => Ok(SubscriptionQuota::error(
                    "codex",
                    CredentialStatus::ParseError,
                    message.unwrap_or_else(|| "Failed to parse credentials".to_string()),
                )),
                CredentialStatus::Expired => {
                    // 即使可能过期也尝试调用 API
                    if let Some(token) = token {
                        let result = query_codex_quota(
                            &token,
                            account_id.as_deref(),
                            "codex",
                            "Authentication failed. Please re-login with Codex CLI.",
                        )
                        .await?;
                        if result.success {
                            return Ok(result);
                        }
                    }
                    Ok(SubscriptionQuota::error(
                        "codex",
                        CredentialStatus::Expired,
                        message.unwrap_or_else(|| "Codex OAuth token may be stale".to_string()),
                    ))
                }
                CredentialStatus::Valid => {
                    let token = token.expect("token must be Some when status is Valid");
                    query_codex_quota(
                        &token,
                        account_id.as_deref(),
                        "codex",
                        "Authentication failed. Please re-login with Codex CLI.",
                    )
                    .await
                }
            }
        }
        "gemini" => {
            let (token, refresh_token, status, message) = read_gemini_credentials().await;

            match status {
                CredentialStatus::NotFound => Ok(SubscriptionQuota::not_found("gemini")),
                CredentialStatus::ParseError => Ok(SubscriptionQuota::error(
                    "gemini",
                    CredentialStatus::ParseError,
                    message.unwrap_or_else(|| "Failed to parse credentials".to_string()),
                )),
                CredentialStatus::Expired => {
                    // Gemini access_token 仅 ~1h 有效，尝试用 refresh_token 刷新
                    if let Some(ref rt) = refresh_token {
                        if let Some(new_token) = refresh_gemini_token(rt).await {
                            return query_gemini_quota(&new_token).await;
                        }
                    }
                    // 刷新失败，尝试用旧 token
                    if let Some(ref token) = token {
                        let result = query_gemini_quota(token).await?;
                        if result.success {
                            return Ok(result);
                        }
                    }
                    Ok(SubscriptionQuota::error(
                        "gemini",
                        CredentialStatus::Expired,
                        message.unwrap_or_else(|| "Gemini OAuth token has expired".to_string()),
                    ))
                }
                CredentialStatus::Valid => {
                    let token = token.expect("token must be Some when status is Valid");
                    query_gemini_quota(&token).await
                }
            }
        }
        _ => Ok(SubscriptionQuota::not_found(tool)),
    }
}

// ── 辅助函数 ──────────────────────────────────────────────

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_seconds_map_to_expected_tier_names() {
        // 官方特例窗口
        assert_eq!(window_seconds_to_tier_name(18000), TIER_FIVE_HOUR);
        assert_eq!(window_seconds_to_tier_name(604800), TIER_SEVEN_DAY);
        // Codex 免费方案的次要窗口是 30 天（30 * 24 * 3600 = 2_592_000 秒）。
        // 前端 TIER_I18N_KEYS 与 tray 月分组都需要认得 "30_day"，见 #3651。
        assert_eq!(window_seconds_to_tier_name(2_592_000), TIER_THIRTY_DAY);
        // 其他窗口按小时/天回退命名
        assert_eq!(window_seconds_to_tier_name(3600), "1_hour");
        assert_eq!(window_seconds_to_tier_name(86400), "1_day");
    }

    use crate::test_support::loopback::{
        ensure_no_proxy_for_loopback, http_response, refused_base_url, spawn_once_server,
    };
    use serde_json::json;

    const FUTURE_SECS: u64 = 4_102_444_800; // 2100-01-01
    const PAST_SECS: u64 = 946_684_800; // 2000-01-01

    fn is_parse_error(status: &CredentialStatus) -> bool {
        matches!(status, CredentialStatus::ParseError)
    }

    // ── Claude credentials ──

    #[test]
    fn claude_credentials_invalid_json_is_parse_error() {
        let (token, status, message) = parse_claude_credentials_json("not json");
        assert!(token.is_none());
        assert!(is_parse_error(&status));
        assert!(message
            .unwrap()
            .contains("Failed to parse credentials JSON"));
    }

    #[test]
    fn claude_credentials_without_oauth_entry_is_parse_error() {
        let (token, status, message) = parse_claude_credentials_json(r#"{"other":{}}"#);
        assert!(token.is_none());
        assert!(is_parse_error(&status));
        assert_eq!(
            message.as_deref(),
            Some("No OAuth entry found in credentials")
        );
    }

    #[test]
    fn claude_credentials_with_malformed_entry_is_parse_error() {
        let (token, status, message) =
            parse_claude_credentials_json(r#"{"claudeAiOauth":{"accessToken":42}}"#);
        assert!(token.is_none());
        assert!(is_parse_error(&status));
        assert!(message.unwrap().contains("Failed to parse OAuth entry"));
    }

    #[test]
    fn claude_credentials_with_missing_or_empty_token_is_parse_error() {
        for content in [
            r#"{"claudeAiOauth":{"accessToken":""}}"#,
            r#"{"claudeAiOauth":{"expiresAt":1}}"#,
        ] {
            let (token, status, message) = parse_claude_credentials_json(content);
            assert!(token.is_none(), "{content}");
            assert!(is_parse_error(&status), "{content}");
            assert_eq!(message.as_deref(), Some("accessToken is empty or missing"));
        }
    }

    #[test]
    fn claude_credentials_expired_token_is_returned_with_expired_status() {
        let content = json!({ "claudeAiOauth": { "accessToken": "tok", "expiresAt": PAST_SECS } })
            .to_string();
        let (token, status, message) = parse_claude_credentials_json(&content);
        assert_eq!(token.as_deref(), Some("tok"));
        assert!(matches!(status, CredentialStatus::Expired));
        assert_eq!(message.as_deref(), Some("OAuth token has expired"));
    }

    #[test]
    fn claude_credentials_valid_with_either_key_and_any_expiry() {
        for content in [
            json!({ "claudeAiOauth": { "accessToken": "tok", "expiresAt": FUTURE_SECS * 1000 } }),
            json!({ "claude.ai_oauth": { "accessToken": "tok" } }),
            json!({ "claudeAiOauth": { "accessToken": "tok", "expiresAt": "garbage" } }),
        ] {
            let (token, status, message) = parse_claude_credentials_json(&content.to_string());
            assert_eq!(token.as_deref(), Some("tok"), "{content}");
            assert!(matches!(status, CredentialStatus::Valid), "{content}");
            assert!(message.is_none());
        }
    }

    #[test]
    fn token_expiry_accepts_seconds_and_milliseconds() {
        assert!(is_token_expired(&json!(PAST_SECS)));
        assert!(!is_token_expired(&json!(FUTURE_SECS)));
        // Values above 1e12 are milliseconds (2020-09-13 here).
        assert!(is_token_expired(&json!(1_600_000_000_000u64)));
        assert!(!is_token_expired(&json!(FUTURE_SECS * 1000)));
        // Negative / fractional numbers are not understood: never expired.
        assert!(!is_token_expired(&json!(-1)));
        assert!(!is_token_expired(&json!(1.5)));
    }

    #[test]
    fn token_expiry_accepts_rfc3339_and_naive_strings() {
        assert!(is_token_expired(&json!("2000-01-01T00:00:00Z")));
        assert!(!is_token_expired(&json!("2100-01-01T00:00:00+08:00")));
        assert!(is_token_expired(&json!("2000-01-01T00:00:00.123")));
        assert!(!is_token_expired(&json!("2100-01-01T00:00:00")));
    }

    #[test]
    fn token_expiry_unknown_formats_are_not_expired() {
        assert!(!is_token_expired(&json!("yesterday")));
        assert!(!is_token_expired(&json!(true)));
        assert!(!is_token_expired(&json!(null)));
    }

    // ── Codex credentials ──

    #[test]
    fn codex_credentials_invalid_json_is_parse_error() {
        let (token, account, status, message) = parse_codex_credentials_json("{");
        assert!(token.is_none() && account.is_none());
        assert!(is_parse_error(&status));
        assert!(message.unwrap().contains("Failed to parse Codex auth JSON"));
    }

    #[test]
    fn codex_api_key_mode_is_not_found() {
        for content in [
            r#"{"auth_mode":"apikey","OPENAI_API_KEY":"sk"}"#,
            r#"{"OPENAI_API_KEY":"sk"}"#,
        ] {
            let (token, _, status, message) = parse_codex_credentials_json(content);
            assert!(token.is_none());
            assert!(matches!(status, CredentialStatus::NotFound), "{content}");
            assert_eq!(message.as_deref(), Some("Codex not using OAuth mode"));
        }
    }

    #[test]
    fn codex_oauth_without_tokens_or_access_token_is_parse_error() {
        let (_, _, status, message) = parse_codex_credentials_json(r#"{"auth_mode":"chatgpt"}"#);
        assert!(is_parse_error(&status));
        assert_eq!(message.as_deref(), Some("No tokens in Codex auth"));

        let (token, _, status, message) = parse_codex_credentials_json(
            r#"{"auth_mode":"chatgpt","tokens":{"access_token":"","account_id":"a"}}"#,
        );
        assert!(token.is_none());
        assert!(is_parse_error(&status));
        assert_eq!(message.as_deref(), Some("access_token is empty or missing"));
    }

    #[test]
    fn codex_stale_token_is_expired_but_kept() {
        let content = json!({
            "auth_mode": "chatgpt",
            "tokens": { "access_token": "tok", "account_id": "acct" },
            "last_refresh": "2000-01-01T00:00:00Z"
        })
        .to_string();
        let (token, account, status, message) = parse_codex_credentials_json(&content);
        assert_eq!(token.as_deref(), Some("tok"));
        assert_eq!(account.as_deref(), Some("acct"));
        assert!(matches!(status, CredentialStatus::Expired));
        assert!(message.unwrap().contains("stale"));
    }

    #[test]
    fn codex_fresh_or_unknown_refresh_time_is_valid() {
        let recent = chrono::Utc::now().to_rfc3339();
        for last_refresh in [Some(recent.as_str()), Some("not a date"), None] {
            let mut auth = json!({
                "auth_mode": "chatgpt",
                "tokens": { "access_token": "tok" }
            });
            if let Some(value) = last_refresh {
                auth["last_refresh"] = json!(value);
            }
            let (token, account, status, message) = parse_codex_credentials_json(&auth.to_string());
            assert_eq!(token.as_deref(), Some("tok"));
            assert!(account.is_none());
            assert!(
                matches!(status, CredentialStatus::Valid),
                "{last_refresh:?}"
            );
            assert!(message.is_none());
        }
        assert!(!is_codex_token_stale("garbage"));
        let seven_days_ago = (chrono::Utc::now() - chrono::Duration::days(7)).to_rfc3339();
        assert!(!is_codex_token_stale(&seven_days_ago));
        let nine_days_ago = (chrono::Utc::now() - chrono::Duration::days(9)).to_rfc3339();
        assert!(is_codex_token_stale(&nine_days_ago));
    }

    // ── Gemini credentials ──

    #[test]
    fn gemini_file_credentials_cover_every_status() {
        let (_, _, status, _) = parse_gemini_file_json("[");
        assert!(is_parse_error(&status));

        let (token, refresh, status, message) =
            parse_gemini_file_json(r#"{"access_token":"","refresh_token":"rt"}"#);
        assert!(token.is_none());
        assert_eq!(
            refresh.as_deref(),
            Some("rt"),
            "refresh token kept for refresh"
        );
        assert!(is_parse_error(&status));
        assert_eq!(message.as_deref(), Some("access_token is empty or missing"));

        let expired = json!({ "access_token": "at", "refresh_token": "rt", "expiry_date": 1_000 });
        let (token, refresh, status, _) = parse_gemini_file_json(&expired.to_string());
        assert_eq!(token.as_deref(), Some("at"));
        assert_eq!(refresh.as_deref(), Some("rt"));
        assert!(matches!(status, CredentialStatus::Expired));

        let valid = json!({ "access_token": "at", "expiry_date": FUTURE_SECS * 1000 });
        let (token, refresh, status, message) = parse_gemini_file_json(&valid.to_string());
        assert_eq!(token.as_deref(), Some("at"));
        assert!(refresh.is_none());
        assert!(matches!(status, CredentialStatus::Valid));
        assert!(message.is_none());
    }

    #[test]
    fn gemini_keychain_credentials_cover_every_status() {
        let (_, _, status, message) = parse_gemini_keychain_json("nope");
        assert!(is_parse_error(&status));
        assert!(message.unwrap().contains("keychain"));

        let valid = json!({ "token": { "accessToken": "at", "refreshToken": "rt", "expiresAt": FUTURE_SECS * 1000 } });
        let (token, refresh, status, _) = parse_gemini_keychain_json(&valid.to_string());
        assert_eq!(token.as_deref(), Some("at"));
        assert_eq!(refresh.as_deref(), Some("rt"));
        assert!(matches!(status, CredentialStatus::Valid));

        let expired = json!({ "token": { "accessToken": "at", "expiresAt": 1_000 } });
        let (_, _, status, _) = parse_gemini_keychain_json(&expired.to_string());
        assert!(matches!(status, CredentialStatus::Expired));

        let missing = json!({ "token": { "refreshToken": "rt" } });
        let (token, refresh, status, _) = parse_gemini_keychain_json(&missing.to_string());
        assert!(token.is_none());
        assert_eq!(refresh.as_deref(), Some("rt"));
        assert!(is_parse_error(&status));

        // A flat (file-format) keychain entry falls back to the file parser.
        let flat = json!({ "access_token": "flat", "expiry_date": FUTURE_SECS * 1000 });
        let (token, _, status, _) = parse_gemini_keychain_json(&flat.to_string());
        assert_eq!(token.as_deref(), Some("flat"));
        assert!(matches!(status, CredentialStatus::Valid));
    }

    // ── Response mapping ──

    #[test]
    fn gemini_models_are_classified_by_family() {
        assert_eq!(classify_gemini_model("gemini-2.5-pro"), TIER_GEMINI_PRO);
        assert_eq!(classify_gemini_model("gemini-2.5-flash"), TIER_GEMINI_FLASH);
        assert_eq!(
            classify_gemini_model("gemini-2.5-flash-lite"),
            TIER_GEMINI_FLASH_LITE
        );
        assert_eq!(
            classify_gemini_model("gemini-embedding"),
            "gemini-embedding"
        );
    }

    #[test]
    fn gemini_buckets_aggregate_minimum_per_family_in_display_order() {
        let bucket =
            |model: Option<&str>, remaining: Option<f64>, reset: Option<&str>| GeminiBucketInfo {
                remaining_fraction: remaining,
                reset_time: reset.map(String::from),
                model_id: model.map(String::from),
            };
        let tiers = aggregate_gemini_buckets(vec![
            bucket(Some("gemini-2.5-flash-lite"), Some(0.9), None),
            bucket(Some("gemini-2.5-flash"), Some(0.8), Some("f1")),
            bucket(Some("gemini-2.5-pro"), Some(0.75), Some("p1")),
            bucket(Some("gemini-2.0-flash"), Some(0.25), Some("f2")),
            bucket(Some("gemini-3-pro"), Some(0.5), None),
            bucket(None, Some(2.0), None),
            bucket(Some("gemini-2.5-flash-lite"), None, None),
        ]);
        let names: Vec<&str> = tiers.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                TIER_GEMINI_PRO,
                TIER_GEMINI_FLASH,
                TIER_GEMINI_FLASH_LITE,
                "unknown"
            ]
        );
        // Lowest remaining wins; its reset time replaces the old one only when set.
        assert_eq!(tiers[0].utilization, 50.0);
        assert_eq!(tiers[0].resets_at.as_deref(), Some("p1"));
        assert_eq!(tiers[1].utilization, 75.0);
        assert_eq!(tiers[1].resets_at.as_deref(), Some("f2"));
        assert!((tiers[2].utilization - 10.0).abs() < 1e-9);
        // remainingFraction is clamped to [0, 1].
        assert_eq!(tiers[3].utilization, 0.0);
        assert!(aggregate_gemini_buckets(Vec::new()).is_empty());
    }

    #[test]
    fn gemini_project_id_accepts_string_or_object() {
        assert_eq!(extract_project_id(&json!("p")).as_deref(), Some("p"));
        assert_eq!(
            extract_project_id(&json!({"id": "a"})).as_deref(),
            Some("a")
        );
        assert_eq!(
            extract_project_id(&json!({"projectId": "b"})).as_deref(),
            Some("b")
        );
        assert_eq!(extract_project_id(&json!({"name": "c"})), None);
        assert_eq!(extract_project_id(&json!(1)), None);
    }

    #[test]
    fn claude_usage_maps_known_unknown_windows_and_extra_usage() {
        let quota = parse_claude_usage(&json!({
            "five_hour": { "utilization": 12.5, "resets_at": "r5" },
            "seven_day": { "utilization": 40.0 },
            "seven_day_opus": { "resets_at": "no-utilization" },
            "seven_day_new_window": { "utilization": 3.0, "resets_at": "rn" },
            "not_a_window": 7,
            "extra_usage": { "is_enabled": true, "monthly_limit": 100.0, "used_credits": 25.0, "currency": "USD" }
        }));
        assert!(quota.success);
        assert!(matches!(quota.credential_status, CredentialStatus::Valid));
        let tiers: Vec<(&str, f64)> = quota
            .tiers
            .iter()
            .map(|t| (t.name.as_str(), t.utilization))
            .collect();
        assert_eq!(
            tiers,
            vec![
                (TIER_FIVE_HOUR, 12.5),
                (TIER_SEVEN_DAY, 40.0),
                ("seven_day_new_window", 3.0)
            ]
        );
        assert_eq!(quota.tiers[0].resets_at.as_deref(), Some("r5"));
        let extra = quota.extra_usage.expect("extra usage");
        assert!(extra.is_enabled);
        assert_eq!(extra.monthly_limit, Some(100.0));
        assert_eq!(extra.used_credits, Some(25.0));
        assert_eq!(extra.utilization, None);
        assert_eq!(extra.currency.as_deref(), Some("USD"));

        let empty = parse_claude_usage(&json!({ "extra_usage": {} }));
        assert!(empty.tiers.is_empty());
        assert!(!empty.extra_usage.expect("defaults").is_enabled);
    }

    #[test]
    fn codex_usage_maps_windows_by_length() {
        let body: CodexUsageResponse = serde_json::from_value(json!({
            "rate_limit": {
                "primary_window": { "used_percent": 20.0, "limit_window_seconds": 18000, "reset_at": 0 },
                "secondary_window": { "used_percent": 5.0 }
            }
        }))
        .unwrap();
        let quota = parse_codex_usage(body, "codex_oauth");
        assert_eq!(quota.tool, "codex_oauth");
        assert!(quota.success);
        assert_eq!(quota.tiers.len(), 2);
        assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
        assert_eq!(quota.tiers[0].utilization, 20.0);
        assert_eq!(
            quota.tiers[0].resets_at.as_deref(),
            Some("1970-01-01T00:00:00+00:00")
        );
        assert_eq!(quota.tiers[1].name, "unknown");
        assert!(quota.tiers[1].resets_at.is_none());

        let empty: CodexUsageResponse = serde_json::from_value(json!({})).unwrap();
        assert!(parse_codex_usage(empty, "codex").tiers.is_empty());
    }

    // ── Transport contract: refused → Err, 401 → Ok(Expired), 5xx → Ok with status ──

    #[tokio::test]
    #[serial_test::serial]
    async fn claude_quota_transport_contract() {
        let _no_proxy = ensure_no_proxy_for_loopback();
        assert!(query_claude_quota_at(&refused_base_url(), "t")
            .await
            .is_err());

        let (url, handle) = spawn_once_server(Some(http_response("401 Unauthorized", "{}")));
        let quota = query_claude_quota_at(&url, "t").await.expect("401 is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
        assert!(matches!(quota.credential_status, CredentialStatus::Expired));

        let (url, handle) =
            spawn_once_server(Some(http_response("503 Service Unavailable", "down")));
        let quota = query_claude_quota_at(&url, "t").await.expect("5xx is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
        assert!(quota.error.unwrap().contains("503"));

        let (url, handle) = spawn_once_server(Some(http_response(
            "200 OK",
            r#"{"five_hour":{"utilization":1.0}}"#,
        )));
        let quota = query_claude_quota_at(&url, "t").await.expect("200 is Ok");
        handle.join().unwrap();
        assert!(quota.success);
        assert_eq!(quota.tiers.len(), 1);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn codex_quota_transport_contract() {
        let _no_proxy = ensure_no_proxy_for_loopback();
        let query = |url: String| async move {
            query_codex_quota_at(&url, "t", Some("acct"), "codex", "re-login").await
        };
        assert!(query(refused_base_url()).await.is_err());

        let (url, handle) = spawn_once_server(Some(http_response("401 Unauthorized", "{}")));
        let quota = query(url).await.expect("401 is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
        assert!(matches!(quota.credential_status, CredentialStatus::Expired));
        assert!(quota.error.unwrap().starts_with("re-login"));

        let (url, handle) =
            spawn_once_server(Some(http_response("500 Internal Server Error", "boom")));
        let quota = query(url).await.expect("5xx is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
        assert!(quota.error.unwrap().contains("500"));

        let (url, handle) = spawn_once_server(Some(http_response("200 OK", "not-json")));
        let quota = query(url).await.expect("bad JSON is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn gemini_quota_transport_contract() {
        let _no_proxy = ensure_no_proxy_for_loopback();
        assert!(query_gemini_quota_at(&refused_base_url(), "t")
            .await
            .is_err());

        let (url, handle) = spawn_once_server(Some(http_response("403 Forbidden", "{}")));
        let quota = query_gemini_quota_at(&url, "t").await.expect("403 is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
        assert!(matches!(quota.credential_status, CredentialStatus::Expired));

        let (url, handle) = spawn_once_server(Some(http_response("502 Bad Gateway", "upstream")));
        let quota = query_gemini_quota_at(&url, "t").await.expect("5xx is Ok");
        handle.join().unwrap();
        assert!(!quota.success);
        assert!(quota.error.unwrap().contains("502"));
    }

    // ── CCS-129: keychain reads are off-runtime and time out ──

    #[cfg(unix)]
    #[tokio::test]
    async fn slow_keychain_program_times_out_quickly() {
        let started = std::time::Instant::now();
        let result = read_keychain_secret(
            "sleep".to_string(),
            vec!["10".to_string()],
            std::time::Duration::from_millis(300),
        )
        .await;
        assert_eq!(result, KeychainRead::TimedOut);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn keychain_program_output_and_failure_are_mapped() {
        let found = read_keychain_secret(
            "sh".to_string(),
            vec!["-c".to_string(), "printf '  {\"a\":1}\\n'".to_string()],
            KEYCHAIN_TIMEOUT,
        )
        .await;
        assert_eq!(found, KeychainRead::Found("{\"a\":1}".to_string()));

        let missing = read_keychain_secret(
            "sh".to_string(),
            vec!["-c".to_string(), "exit 44".to_string()],
            KEYCHAIN_TIMEOUT,
        )
        .await;
        assert_eq!(missing, KeychainRead::Missing);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn keychain_timeout_without_file_returns_deterministic_error() {
        let started = std::time::Instant::now();
        let creds = read_with_keychain_fallback(
            read_keychain_secret(
                "sleep".to_string(),
                vec!["10".to_string()],
                std::time::Duration::from_millis(300),
            ),
            parse_codex_credentials_json,
            false,
            || panic!("file must not be read when it does not exist"),
            || {
                (
                    None,
                    None,
                    CredentialStatus::ParseError,
                    Some(KEYCHAIN_TIMEOUT_MESSAGE.to_string()),
                )
            },
        )
        .await;
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        assert!(matches!(creds.2, CredentialStatus::ParseError));
        assert_eq!(creds.3.as_deref(), Some(KEYCHAIN_TIMEOUT_MESSAGE));
    }

    #[tokio::test]
    async fn keychain_timeout_falls_back_to_auth_file() {
        let dir = tempfile::tempdir().unwrap();
        let auth = dir.path().join("auth.json");
        std::fs::write(
            &auth,
            r#"{"auth_mode":"chatgpt","tokens":{"access_token":"file-token","account_id":"acc"}}"#,
        )
        .unwrap();
        let creds = read_with_keychain_fallback(
            std::future::ready(KeychainRead::TimedOut),
            parse_codex_credentials_json,
            auth.exists(),
            || parse_codex_credentials_json(&std::fs::read_to_string(&auth).unwrap()),
            || panic!("must fall back to the file instead of erroring"),
        )
        .await;
        assert_eq!(creds.0.as_deref(), Some("file-token"));
        assert!(matches!(creds.2, CredentialStatus::Valid));
    }

    #[tokio::test]
    async fn keychain_hit_wins_and_missing_reads_file() {
        let hit = read_with_keychain_fallback(
            std::future::ready(KeychainRead::Found(
                r#"{"claudeAiOauth":{"accessToken":"kc"}}"#.to_string(),
            )),
            parse_claude_credentials_json,
            true,
            || panic!("file must not be read on keychain hit"),
            || panic!("no timeout"),
        )
        .await;
        assert_eq!(hit.0.as_deref(), Some("kc"));

        let miss = read_with_keychain_fallback(
            std::future::ready(KeychainRead::Missing),
            parse_claude_credentials_json,
            false,
            || (None, CredentialStatus::NotFound, None),
            || panic!("no timeout"),
        )
        .await;
        assert!(matches!(miss.1, CredentialStatus::NotFound));
    }
}

#[cfg(test)]
mod error_kind_tests {
    use super::{CredentialStatus, SubscriptionQuota, UsageErrorKind};

    #[test]
    fn error_kind_defaults_follow_credential_status() {
        let kind = |status| SubscriptionQuota::error("claude", status, "m".into()).error_kind;
        assert_eq!(kind(CredentialStatus::Expired), Some(UsageErrorKind::Auth));
        assert_eq!(
            kind(CredentialStatus::NotFound),
            Some(UsageErrorKind::NotConfigured)
        );
        assert_eq!(
            kind(CredentialStatus::ParseError),
            Some(UsageErrorKind::Parse)
        );
        assert_eq!(
            kind(CredentialStatus::Valid),
            Some(UsageErrorKind::Upstream)
        );
        assert_eq!(
            SubscriptionQuota::not_found("codex").error_kind,
            Some(UsageErrorKind::NotConfigured)
        );
        let refined = SubscriptionQuota::error("claude", CredentialStatus::Valid, "m".into())
            .with_kind(UsageErrorKind::from_http_status(503), Some(503));
        assert_eq!(refined.error_kind, Some(UsageErrorKind::Transient));
        assert_eq!(refined.http_status, Some(503));
    }

    #[test]
    fn camel_case_wire_fields_and_legacy_cache_compat() {
        let quota = SubscriptionQuota::error("claude", CredentialStatus::Valid, "m".into())
            .with_kind(UsageErrorKind::RateLimited, Some(429));
        let v = serde_json::to_value(&quota).unwrap();
        assert_eq!(v["errorKind"], "rate_limited");
        assert_eq!(v["httpStatus"], 429);

        // Cached data written before CCS-149 has neither field.
        let legacy = serde_json::json!({
            "tool": "claude", "credentialStatus": "valid", "credentialMessage": null,
            "success": false, "tiers": [], "extraUsage": null,
            "error": "API error (HTTP 500)", "queriedAt": 1
        });
        let parsed: SubscriptionQuota = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.error_kind, None);
    }
}

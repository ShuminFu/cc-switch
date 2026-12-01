//! Codex CLI (ChatGPT OAuth) subscription quota.

use super::*;

pub(super) struct Codex;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<SubscriptionQuota> = Vendor {
    priority: 20,
    sources: &[&Codex],
};

impl QuotaSource for Codex {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        "codex"
    }

    /// Subscriptions are selected by CLI tool name.
    fn matches(&self, tool: &str) -> bool {
        tool == "codex"
    }

    fn missing_credentials(&self, _req: &QuotaRequest<'_>) -> Option<&'static str> {
        None
    }

    fn query<'a>(&'a self, _req: &'a QuotaRequest<'a>) -> QuotaFuture<'a, SubscriptionQuota> {
        Box::pin(query_subscription())
    }
}

/// Read the CLI's credentials and query the official quota.
async fn query_subscription() -> Result<SubscriptionQuota, String> {
    let (token, account_id, status, message) = blocking_read(read_codex_credentials).await;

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
fn read_codex_credentials() -> CodexCredentials {
    #[cfg(target_os = "macos")]
    {
        if let Some(result) = read_codex_credentials_from_keychain() {
            return result;
        }
    }

    read_codex_credentials_from_file()
}

/// 从 macOS Keychain 读取 Codex 凭据
#[cfg(target_os = "macos")]
fn read_codex_credentials_from_keychain() -> Option<CodexCredentials> {
    let output = std::process::Command::new("security")
        .args(["find-generic-password", "-s", "Codex Auth", "-w"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let json_str = String::from_utf8(output.stdout).ok()?;
    let json_str = json_str.trim();
    if json_str.is_empty() {
        return None;
    }

    Some(parse_codex_credentials_json(json_str))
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
pub(super) fn window_seconds_to_tier_name(secs: i64) -> String {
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
        "https://chatgpt.com/backend-api/wham/usage",
        access_token,
        account_id,
        tool_label,
        expired_message,
    )
    .await
}

async fn query_codex_quota_at(
    url: &str,
    access_token: &str,
    account_id: Option<&str>,
    tool_label: &str,
    expired_message: &str,
) -> Result<SubscriptionQuota, String> {
    let mut rb = crate::proxy::http_client::get()
        .get(url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("User-Agent", "codex-cli")
        .header("Accept", "application/json");

    if let Some(id) = account_id {
        rb = rb.header("ChatGPT-Account-Id", id);
    }

    let call = Call {
        tool: tool_label,
        network: "Network error",
        failed: "API error",
        response: "API response",
    };
    let body: CodexUsageResponse = match fetch_json(&call, rb, |status| {
        format!("{expired_message} (HTTP {status})")
    })
    .await?
    {
        Ok(body) => body,
        Err(failed) => return Ok(failed),
    };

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

    Ok(SubscriptionQuota {
        tool: tool_label.to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers,
        extra_usage: None,
        error: None,
        queried_at: Some(now_millis()),
    })
}

#[cfg(test)]
mod tests {
    //! Recorded-response tests (CCS-605).

    use super::*;
    use crate::services::quota::testing::serve;

    #[tokio::test]
    async fn codex_recorded_wham_usage_response() {
        let body = r#"{
            "plan_type": "plus",
            "rate_limit": {
                "allowed": true,
                "limit_reached": false,
                "primary_window": {"used_percent": 17.0, "limit_window_seconds": 18000, "reset_at": 1764565200},
                "secondary_window": {"used_percent": 4.0, "limit_window_seconds": 604800, "reset_at": 1765000000}
            }
        }"#;
        let mut server = serve("200 OK", body, "/backend-api/wham/usage");
        let quota = query_codex_quota_at(
            &server.url,
            "tok",
            Some("acct-1"),
            "codex",
            "Please re-login",
        )
        .await
        .unwrap();
        assert!(quota.success);
        assert_eq!(quota.tool, "codex");
        assert_eq!(quota.tiers.len(), 2);
        assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
        assert_eq!(quota.tiers[0].utilization, 17.0);
        assert!(quota.tiers[0].resets_at.is_some());
        assert_eq!(quota.tiers[1].name, TIER_SEVEN_DAY);
        let request = server.request_lowercase();
        assert!(request.contains("chatgpt-account-id: acct-1"), "{request}");
        assert!(request.contains("user-agent: codex-cli"), "{request}");
    }

    #[tokio::test]
    async fn codex_recorded_403_uses_caller_message() {
        let server = serve("403 Forbidden", "{}", "/");
        let quota = query_codex_quota_at(
            &server.url,
            "tok",
            None,
            "codex_oauth",
            "Please re-login via cc-switch.",
        )
        .await
        .unwrap();
        assert_eq!(quota.tool, "codex_oauth");
        assert!(matches!(quota.credential_status, CredentialStatus::Expired));
        assert_eq!(
            quota.error.as_deref(),
            Some("Please re-login via cc-switch. (HTTP 403 Forbidden)")
        );
    }
}

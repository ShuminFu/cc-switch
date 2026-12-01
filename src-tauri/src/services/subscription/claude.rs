//! Claude Code (Claude.ai OAuth) subscription quota.

use super::*;

pub(super) struct Claude;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<SubscriptionQuota> = Vendor {
    priority: 10,
    sources: &[&Claude],
};

impl QuotaSource for Claude {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        "claude"
    }

    /// Subscriptions are selected by CLI tool name.
    fn matches(&self, tool: &str) -> bool {
        tool == "claude"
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
    // 凭据读取会启动 `security` 子进程并读文件：放到阻塞线程池，避免占用 tokio worker
    let (token, status, message) = blocking_read(read_claude_credentials).await;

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
fn read_claude_credentials() -> (Option<String>, CredentialStatus, Option<String>) {
    // 来源 1: macOS Keychain
    #[cfg(target_os = "macos")]
    {
        if let Some(result) = read_claude_credentials_from_keychain() {
            return result;
        }
    }

    // 来源 2: 凭据文件
    read_claude_credentials_from_file()
}

/// 从 macOS Keychain 读取 Claude 凭据
#[cfg(target_os = "macos")]
fn read_claude_credentials_from_keychain(
) -> Option<(Option<String>, CredentialStatus, Option<String>)> {
    let output = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Claude Code-credentials",
            "-w",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None; // Keychain 中无此条目，回退到文件
    }

    let json_str = String::from_utf8(output.stdout).ok()?;
    let json_str = json_str.trim();
    if json_str.is_empty() {
        return None;
    }

    Some(parse_claude_credentials_json(json_str))
}

/// 从文件读取 Claude 凭据
fn read_claude_credentials_from_file() -> (Option<String>, CredentialStatus, Option<String>) {
    let cred_path = config::get_claude_config_dir().join(".credentials.json");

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
const API_CALL_CLAUDE: Call<'static> = Call {
    tool: "claude",
    network: "Network error",
    failed: "API error",
    response: "API response",
};

async fn query_claude_quota(access_token: &str) -> Result<SubscriptionQuota, String> {
    query_claude_quota_at("https://api.anthropic.com/api/oauth/usage", access_token).await
}

async fn query_claude_quota_at(url: &str, access_token: &str) -> Result<SubscriptionQuota, String> {
    let rb = crate::proxy::http_client::get()
        .get(url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("Accept", "application/json");
    let body: serde_json::Value = match fetch_json(&API_CALL_CLAUDE, rb, |status| {
        format!("Authentication failed (HTTP {status}). Please re-login with Claude CLI.")
    })
    .await?
    {
        Ok(body) => body,
        Err(failed) => return Ok(failed),
    };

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

    Ok(SubscriptionQuota {
        tool: "claude".to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers,
        extra_usage,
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
    async fn claude_recorded_oauth_usage_response() {
        let body = r#"{
            "five_hour": {"utilization": 12.0, "resets_at": "2026-12-01T05:00:00Z"},
            "seven_day": {"utilization": 40.0, "resets_at": "2026-12-05T00:00:00Z"},
            "seven_day_opus": null,
            "seven_day_new_window": {"utilization": 3.0, "resets_at": null},
            "extra_usage": {"is_enabled": true, "monthly_limit": 50.0, "used_credits": 12.5,
                            "utilization": 25.0, "currency": "USD"}
        }"#;
        let mut server = serve("200 OK", body, "/api/oauth/usage");
        let quota = query_claude_quota_at(&server.url, "oauth-token")
            .await
            .unwrap();
        assert!(quota.success);
        let names: Vec<&str> = quota.tiers.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["five_hour", "seven_day", "seven_day_new_window"]);
        assert_eq!(quota.tiers[1].utilization, 40.0);
        let extra = quota.extra_usage.unwrap();
        assert!(extra.is_enabled);
        assert_eq!(extra.used_credits, Some(12.5));
        let request = server.request_lowercase();
        assert!(
            request.contains("authorization: bearer oauth-token"),
            "{request}"
        );
        assert!(
            request.contains("anthropic-beta: oauth-2025-04-20"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn claude_recorded_401_asks_for_relogin() {
        let server = serve("401 Unauthorized", "{}", "/");
        let quota = query_claude_quota_at(&server.url, "expired").await.unwrap();
        assert!(!quota.success);
        assert!(matches!(quota.credential_status, CredentialStatus::Expired));
        assert_eq!(
            quota.error.as_deref(),
            Some("Authentication failed (HTTP 401 Unauthorized). Please re-login with Claude CLI.")
        );
    }

    #[tokio::test]
    async fn claude_recorded_invalid_json_is_deterministic() {
        let server = serve("200 OK", "not-json", "/");
        let quota = query_claude_quota_at(&server.url, "t").await.unwrap();
        assert!(!quota.success);
        assert!(quota
            .error
            .unwrap()
            .starts_with("Failed to parse API response"));
    }
}

//! Codex OAuth Tauri Commands
//!
//! 提供 OpenAI ChatGPT Plus/Pro OAuth 认证相关的 Tauri 命令。
//!
//! 大部分认证命令通过通用 `auth_*` 命令（参见 `commands::auth`）暴露给前端，
//! 此处定义 State wrapper 以及 Codex OAuth 专属的订阅额度和模型列表查询命令。

use crate::error::CommandError;
use crate::proxy::providers::codex_oauth_auth::{CodexOAuthError, CodexOAuthManager};
use crate::services::model_fetch::FetchedModel;
use crate::services::subscription::{query_codex_quota, CredentialStatus, SubscriptionQuota};
use std::sync::Arc;
use tauri::State;

/// Codex OAuth 认证状态
///
/// `CodexOAuthManager` is internally synchronised (per-field locks plus
/// per-account refresh mutexes), so the managed state holds it directly: no
/// outer lock is ever held across OAuth network or disk I/O.
pub struct CodexOAuthState(pub Arc<CodexOAuthManager>);

/// 查询 Codex OAuth (ChatGPT Plus/Pro) 订阅额度
///
/// - `account_id` 未指定时回退到 `CodexOAuthManager` 的默认账号
/// - 没有任何账号时返回 `not_found`，前端 `SubscriptionQuotaView` 会静默不渲染
/// - 复用 `services::subscription::query_codex_quota`，因此 wham/usage 端点协议
///   与 Codex CLI 路径完全一致
#[tauri::command(rename_all = "camelCase")]
pub async fn get_codex_oauth_quota(
    account_id: Option<String>,
    state: State<'_, CodexOAuthState>,
) -> Result<SubscriptionQuota, String> {
    let manager = &state.0;

    // 解析最终使用的账号 ID：显式（去空白，空串视为未指定）> 默认账号 > 无账号 (not_found)
    let resolved = match account_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => Some(id.to_string()),
        None => manager.default_account_id().await,
    };
    let Some(id) = resolved else {
        return Ok(SubscriptionQuota::not_found("codex_oauth"));
    };

    // 获取（必要时自动刷新）access_token
    let token = match manager.get_valid_token_for_account(&id).await {
        Ok(t) => t,
        Err(e) => return map_codex_token_error(e),
    };

    // 瞬时传输失败以 Err 传播（前端 reject → retry + 保留上次成功值）。
    query_codex_quota(
        &token,
        Some(&id),
        "codex_oauth",
        "Codex OAuth access token expired or rejected. Please re-login via cc-switch.",
    )
    .await
}

/// 把取 token 失败映射为额度查询结果。
///
/// - 网络错误是瞬时的：返回 `Err`，前端重试并保留上次成功的额度；
/// - Refresh Token 失效才是确定性的“已过期”；
/// - 账号不存在为 `not_found`；
/// - 其他错误返回 `success: false`，但不标记为过期。
fn map_codex_token_error(err: CodexOAuthError) -> Result<SubscriptionQuota, String> {
    const TOOL: &str = "codex_oauth";
    match err {
        // Transient: Err keeps the last good quota and lets the frontend retry.
        CodexOAuthError::NetworkError(_) | CodexOAuthError::ServerUnavailable(_) => {
            Err(format!("Codex OAuth token refresh failed: {err}"))
        }
        CodexOAuthError::RateLimited(_) => Ok(SubscriptionQuota::error(
            TOOL,
            CredentialStatus::Valid,
            format!("Codex OAuth token refresh rate limited: {err}"),
        )
        .with_kind(crate::provider::UsageErrorKind::RateLimited, Some(429))),
        CodexOAuthError::RefreshTokenInvalid => Ok(SubscriptionQuota::error(
            TOOL,
            CredentialStatus::Expired,
            format!("Codex OAuth token unavailable: {err}"),
        )),
        CodexOAuthError::AccountNotFound(_) => Ok(SubscriptionQuota::not_found(TOOL)),
        CodexOAuthError::AuthorizationPending
        | CodexOAuthError::AccessDenied
        | CodexOAuthError::ExpiredToken
        | CodexOAuthError::TokenFetchFailed(_)
        | CodexOAuthError::ParseError(_)
        | CodexOAuthError::IoError(_) => Ok(SubscriptionQuota::error(
            TOOL,
            CredentialStatus::ParseError,
            format!("Codex OAuth token unavailable: {err}"),
        )),
    }
}

/// 获取 Codex OAuth (ChatGPT Plus/Pro) 可用模型列表
///
/// ChatGPT Codex 反代使用 `chatgpt.com/backend-api/codex/*`，不是 OpenAI 兼容
/// `/v1/models`。这里复用托管 OAuth 账号的 access_token，直接读取 Codex 后端
/// 暴露的模型列表端点。
#[tauri::command(rename_all = "camelCase")]
pub async fn get_codex_oauth_models(
    account_id: Option<String>,
    state: State<'_, CodexOAuthState>,
) -> Result<Vec<FetchedModel>, CommandError> {
    let manager = &state.0;
    let resolved = match account_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => Some(id.to_string()),
        None => manager.default_account_id().await,
    };
    let Some(id) = resolved else {
        return Err("No ChatGPT account available".to_string().into());
    };

    let token = manager
        .get_valid_token_for_account(&id)
        .await
        .map_err(|e| CommandError::from(format!("Codex OAuth token unavailable: {e}")))?;

    crate::services::codex_oauth_models::fetch_models_with_token(&token, &id)
        .await
        .map_err(CommandError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_token_errors_are_classified() {
        assert!(map_codex_token_error(CodexOAuthError::NetworkError("reset".into())).is_err());
        assert!(map_codex_token_error(CodexOAuthError::ServerUnavailable("503".into())).is_err());
        let limited = map_codex_token_error(CodexOAuthError::RateLimited("429".into())).unwrap();
        assert!(!limited.success);
        assert_eq!(
            limited.error_kind,
            Some(crate::provider::UsageErrorKind::RateLimited)
        );
        assert!(!matches!(
            limited.credential_status,
            CredentialStatus::Expired
        ));

        let expired = map_codex_token_error(CodexOAuthError::RefreshTokenInvalid).unwrap();
        assert!(matches!(
            expired.credential_status,
            CredentialStatus::Expired
        ));
        assert!(!expired.success);

        let missing = map_codex_token_error(CodexOAuthError::AccountNotFound("a".into())).unwrap();
        assert!(matches!(
            missing.credential_status,
            CredentialStatus::NotFound
        ));

        for other in [
            CodexOAuthError::AuthorizationPending,
            CodexOAuthError::AccessDenied,
            CodexOAuthError::ExpiredToken,
            CodexOAuthError::TokenFetchFailed("x".into()),
            CodexOAuthError::ParseError("x".into()),
            CodexOAuthError::IoError("x".into()),
        ] {
            let quota = map_codex_token_error(other).unwrap();
            assert!(!quota.success);
            assert!(!matches!(
                quota.credential_status,
                CredentialStatus::Expired
            ));
        }
    }
}

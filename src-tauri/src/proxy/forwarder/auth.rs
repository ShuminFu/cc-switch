//! Dynamic credential resolution for `forward()` (REF-03): GitHub Copilot and
//! Codex OAuth tokens come from their account managers, not the provider config.

use super::*;

impl RequestForwarder {
    /// Fetch a valid GitHub Copilot token for the provider's linked account.
    pub(super) async fn resolve_copilot_auth(
        &self,
        provider: &Provider,
    ) -> Result<AuthInfo, ProxyError> {
        if let Some(app_handle) = &self.app_handle {
            let copilot_state = app_handle.state::<CopilotAuthState>();
            let copilot_auth: tokio::sync::RwLockReadGuard<'_, CopilotAuthManager> =
                copilot_state.0.read().await;

            // 从 provider.meta 获取关联的 GitHub 账号 ID（多账号支持）
            let account_id = provider
                .meta
                .as_ref()
                .and_then(|m| m.managed_account_id_for("github_copilot"));

            // 根据账号 ID 获取对应 token（向后兼容：无账号 ID 时使用第一个账号）
            let token_result = match &account_id {
                Some(id) => {
                    log::debug!("[Copilot] 使用指定账号 {id} 获取 token");
                    copilot_auth.get_valid_token_for_account(id).await
                }
                None => {
                    log::debug!("[Copilot] 使用默认账号获取 token");
                    copilot_auth.get_valid_token().await
                }
            };

            match token_result {
                Ok(token) => {
                    log::debug!(
                        "[Copilot] 成功获取 Copilot token (account={})",
                        account_id.as_deref().unwrap_or("default")
                    );
                    Ok(AuthInfo::new(token, AuthStrategy::GitHubCopilot))
                }
                Err(e) => {
                    log::error!(
                        "[Copilot] 获取 Copilot token 失败 (account={}): {e}",
                        account_id.as_deref().unwrap_or("default")
                    );
                    Err(ProxyError::AuthError(crate::tr!(
                        "proxy.copilotAuthFailed",
                        e
                    )))
                }
            }
        } else {
            log::error!("[Copilot] AppHandle 不可用");
            Err(ProxyError::AuthError(crate::tr!(
                "proxy.copilotAuthUnavailable"
            )))
        }
    }

    /// Fetch a valid Codex OAuth access token and the ChatGPT account id to send.
    pub(super) async fn resolve_codex_oauth_auth(
        &self,
        provider: &Provider,
    ) -> Result<(AuthInfo, Option<String>), ProxyError> {
        if let Some(app_handle) = &self.app_handle {
            let codex_state = app_handle.state::<CodexOAuthState>();
            let codex_auth: tokio::sync::RwLockReadGuard<'_, CodexOAuthManager> =
                codex_state.0.read().await;

            // 从 provider.meta 获取关联的 ChatGPT 账号 ID
            let account_id = provider
                .meta
                .as_ref()
                .and_then(|m| m.managed_account_id_for("codex_oauth"));

            let token_result = match &account_id {
                Some(id) => {
                    log::debug!("[CodexOAuth] 使用指定账号 {id} 获取 token");
                    codex_auth.get_valid_token_for_account(id).await
                }
                None => {
                    log::debug!("[CodexOAuth] 使用默认账号获取 token");
                    codex_auth.get_valid_token().await
                }
            };

            match token_result {
                Ok(token) => {
                    let auth = AuthInfo::new(token, AuthStrategy::CodexOAuth);
                    // 解析使用的 account_id（用于注入 ChatGPT-Account-Id header）
                    let resolved_account_id = match account_id {
                        Some(id) => Some(id),
                        None => codex_auth.default_account_id().await,
                    };
                    log::debug!(
                        "[CodexOAuth] 成功获取 access_token (account={})",
                        resolved_account_id.as_deref().unwrap_or("default")
                    );
                    Ok((auth, resolved_account_id))
                }
                Err(e) => {
                    log::error!("[CodexOAuth] 获取 access_token 失败: {e}");
                    Err(ProxyError::AuthError(crate::tr!(
                        "proxy.codexOauthFailed",
                        e
                    )))
                }
            }
        } else {
            log::error!("[CodexOAuth] AppHandle 不可用");
            Err(ProxyError::AuthError(crate::tr!(
                "proxy.codexOauthUnavailable"
            )))
        }
    }
}

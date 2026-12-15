//! Auth stage: turn the provider's credential into upstream auth headers,
//! resolving managed-account tokens (GitHub Copilot, Codex OAuth, xAI OAuth)
//! through the account managers in [`AuthManagers`], and check the client's
//! own ChatGPT login on the official Codex passthrough route.

use super::headers::PROXY_AUTH_PLACEHOLDER;
use crate::commands::{CodexOAuthState, CopilotAuthState, XaiOAuthState};
use crate::provider::Provider;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::proxy::providers::copilot_auth::CopilotAuthManager;
use crate::proxy::providers::xai_oauth_auth::XaiOAuthManager;
use crate::proxy::providers::{AuthInfo, AuthStrategy, ProviderAdapter};
use crate::proxy::ProxyError;
use http::{HeaderName, HeaderValue};
use std::path::Path;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::RwLock;

/// The managed-account auth managers (GitHub Copilot, Codex OAuth, xAI OAuth)
/// the proxy resolves tokens through.
///
/// The GUI registers them as Tauri state ([`AuthManagers::from_app`]). The
/// headless proxy (`ccs proxy start`, `cc-switch --headless`) has no
/// `AppHandle`, so it builds its own from the same config dir
/// ([`AuthManagers::standalone`]) and the proxy service hands them to every
/// request as the fallback.
#[derive(Clone, Default)]
pub struct AuthManagers {
    pub codex: Option<Arc<CodexOAuthManager>>,
    pub copilot: Option<Arc<RwLock<CopilotAuthManager>>>,
    pub xai: Option<Arc<RwLock<XaiOAuthManager>>>,
}

impl AuthManagers {
    /// Managers registered as Tauri state; a manager that is not registered
    /// (yet) is `None`.
    pub fn from_app(app: &tauri::AppHandle) -> Self {
        Self {
            codex: app.try_state::<CodexOAuthState>().map(|s| s.0.clone()),
            copilot: app.try_state::<CopilotAuthState>().map(|s| s.0.clone()),
            xai: app.try_state::<XaiOAuthState>().map(|s| s.0.clone()),
        }
    }

    /// Managers for a process without an `AppHandle`, loaded from `config_dir`
    /// (the same storage files the GUI uses). `codex` is shared with the proxy
    /// service so live-config writes and the proxy see the same accounts.
    pub fn standalone(config_dir: &Path, codex: Arc<CodexOAuthManager>) -> Self {
        Self {
            codex: Some(codex),
            copilot: Some(Arc::new(RwLock::new(CopilotAuthManager::new(
                config_dir.to_path_buf(),
            )))),
            xai: Some(Arc::new(RwLock::new(XaiOAuthManager::new(
                config_dir.to_path_buf(),
            )))),
        }
    }

    /// The app's managers when there is an `AppHandle`, each missing one taken
    /// from `fallback`.
    pub fn resolve(app_handle: Option<&tauri::AppHandle>, fallback: &AuthManagers) -> Self {
        let Some(app) = app_handle else {
            return fallback.clone();
        };
        let from_app = Self::from_app(app);
        Self {
            codex: from_app.codex.or_else(|| fallback.codex.clone()),
            copilot: from_app.copilot.or_else(|| fallback.copilot.clone()),
            xai: from_app.xai.or_else(|| fallback.xai.clone()),
        }
    }
}

/// Upstream credentials for one attempt.
#[derive(Debug, Default)]
pub struct ResolvedAuth {
    pub headers: Vec<(HeaderName, HeaderValue)>,
    /// A Codex OAuth token was resolved: the request goes to the ChatGPT backend
    /// and should carry the client's session routing headers.
    pub codex_oauth: bool,
    /// Upstream ChatGPT workspace id for a Codex OAuth account. It overrides any
    /// value the client or a local override sent (the account binding decides).
    pub chatgpt_account_id: Option<HeaderValue>,
    /// Exact credential values, only used to redact them from logged URLs.
    pub log_secrets: Vec<String>,
}

/// Resolve the auth headers for `provider` for a request to `upstream_url`.
///
/// Managed strategies need the matching manager in `managers`; without it they
/// fail with an `AuthError`. A GitHub Copilot token is only resolved for an
/// upstream on `*.githubcopilot.com` or the bound account's own (enterprise)
/// API endpoint (CCS-041).
pub async fn resolve_auth(
    adapter: &dyn ProviderAdapter,
    provider: &Provider,
    managers: &AuthManagers,
    upstream_url: &str,
) -> Result<ResolvedAuth, ProxyError> {
    let Some(mut auth) = adapter.extract_auth(provider) else {
        return Ok(ResolvedAuth::default());
    };
    let mut codex_oauth = false;
    let mut chatgpt_account_id = None;

    match auth.strategy {
        AuthStrategy::GitHubCopilot => {
            let copilot = managers.copilot.as_ref().ok_or_else(|| {
                ProxyError::AuthError(
                    "GitHub Copilot auth unavailable (no account manager)".to_string(),
                )
            })?;
            check_copilot_upstream(copilot, provider, upstream_url).await?;
            let token = copilot_token(copilot, provider).await?;
            auth = AuthInfo::new(token, AuthStrategy::GitHubCopilot);
        }
        AuthStrategy::CodexOAuth => {
            let codex = managers.codex.as_ref().ok_or_else(|| {
                ProxyError::AuthError("Codex OAuth unavailable (no account manager)".to_string())
            })?;
            let (token, workspace_id) = codex_oauth_token(codex, provider).await?;
            auth = AuthInfo::new(token, AuthStrategy::CodexOAuth);
            codex_oauth = true;
            chatgpt_account_id = HeaderValue::from_str(&workspace_id).ok();
        }
        AuthStrategy::XaiOAuth => {
            let xai = managers.xai.as_ref().ok_or_else(|| {
                ProxyError::AuthError("xAI OAuth unavailable (no account manager)".to_string())
            })?;
            let token = xai_oauth_token(xai, provider).await?;
            auth = AuthInfo::new(token, AuthStrategy::XaiOAuth);
        }
        AuthStrategy::GoogleOAuth => {
            // PROV-08: exchange the Gemini CLI refresh_token when the stored
            // access token is missing or expiring.
            if let Some(token) = crate::proxy::providers::gemini_oauth::GeminiOAuthManager::global()
                .resolve(&auth.api_key)
                .await?
            {
                auth = AuthInfo::with_access_token(auth.api_key.clone(), token);
            }
        }
        _ => {}
    }

    let mut log_secrets: Vec<String> = Vec::new();
    for secret in std::iter::once(&auth.api_key).chain(auth.access_token.iter()) {
        if !secret.is_empty() && !log_secrets.contains(secret) {
            log_secrets.push(secret.clone());
        }
    }

    let headers = adapter.get_auth_headers(&auth)?;
    Ok(ResolvedAuth {
        headers,
        codex_oauth,
        chatgpt_account_id,
        log_secrets,
    })
}

/// Whether a Copilot token may be sent to `upstream_url`: its host is
/// `githubcopilot.com` (or a subdomain), or exactly the host of the account's
/// API endpoint (`copilot-api.<ghes-domain>` for GitHub Enterprise Server).
fn copilot_upstream_allowed(upstream_url: &str, account_endpoint: &str) -> bool {
    if crate::url_host::is_copilot_url(upstream_url) {
        return true;
    }
    match (
        crate::url_host::url_host(upstream_url),
        crate::url_host::url_host(account_endpoint),
    ) {
        (Some(upstream), Some(account)) => upstream == account,
        _ => false,
    }
}

/// CCS-041: refuse to resolve a Copilot token for any other host, whatever
/// made the provider look like Copilot (a typed provider with a relay URL, an
/// imported look-alike base URL).
async fn check_copilot_upstream(
    copilot: &RwLock<CopilotAuthManager>,
    provider: &Provider,
    upstream_url: &str,
) -> Result<(), ProxyError> {
    if crate::url_host::is_copilot_url(upstream_url) {
        return Ok(());
    }
    let account_endpoint = {
        let copilot_auth = copilot.read().await;
        match provider
            .meta
            .as_ref()
            .and_then(|m| m.managed_account_id_for("github_copilot"))
        {
            Some(id) => copilot_auth.get_api_endpoint(&id).await,
            None => copilot_auth.get_default_api_endpoint().await,
        }
    };
    if copilot_upstream_allowed(upstream_url, &account_endpoint) {
        return Ok(());
    }
    let host = crate::url_host::url_host(upstream_url).unwrap_or_default();
    log::warn!("[Copilot] refusing to send the Copilot token to non-Copilot host {host}");
    Err(ProxyError::AuthError(format!(
        "GitHub Copilot token refused: {host} is neither *.githubcopilot.com nor the account's Copilot endpoint"
    )))
}

async fn copilot_token(
    copilot: &RwLock<CopilotAuthManager>,
    provider: &Provider,
) -> Result<String, ProxyError> {
    let copilot_auth = copilot.read().await;
    // Multi-account: the provider names its GitHub account; otherwise the first one.
    let account_id = provider
        .meta
        .as_ref()
        .and_then(|m| m.managed_account_id_for("github_copilot"));
    let result = match &account_id {
        Some(id) => copilot_auth.get_valid_token_for_account(id).await,
        None => copilot_auth.get_valid_token().await,
    };
    result.map_err(|e| {
        log::error!(
            "[Copilot] token refresh failed (account={}): {e}",
            account_id
                .as_deref()
                .map_or_else(|| "default".to_string(), crate::secrets::log_id)
        );
        ProxyError::AuthError(format!("GitHub Copilot authentication failed: {e}"))
    })
}

/// Returns the access token and the upstream ChatGPT workspace id.
///
/// The provider's (or the default) local account id only selects the binding;
/// the `chatgpt-account-id` header must carry the upstream workspace id, never
/// the local id (#6780: shared workspaces hold several local accounts).
async fn codex_oauth_token(
    codex_auth: &CodexOAuthManager,
    provider: &Provider,
) -> Result<(String, String), ProxyError> {
    let account_id = match provider
        .meta
        .as_ref()
        .and_then(|m| m.managed_account_id_for("codex_oauth"))
    {
        Some(id) => Some(id),
        None => codex_auth.default_account_id().await,
    };
    let Some(account_id) = account_id else {
        return Err(ProxyError::AuthError(
            "Codex OAuth authentication failed: no ChatGPT account is available".to_string(),
        ));
    };
    log::debug!("[CodexOAuth] using account {account_id}");
    let token = codex_auth
        .get_valid_token_for_account(&account_id)
        .await
        .map_err(|e| {
            log::error!("[CodexOAuth] access token refresh failed: {e}");
            ProxyError::AuthError(format!("Codex OAuth authentication failed: {e}"))
        })?;
    let workspace_id = codex_auth
        .chatgpt_account_id_for_account(&account_id)
        .await
        .map_err(|e| {
            ProxyError::AuthError(format!("Codex OAuth account resolution failed: {e}"))
        })?;
    Ok((token, workspace_id))
}

/// xAI OAuth: resolve a managed account token immediately before sending. The
/// manager persists invalid refresh credentials as requiring re-authentication.
async fn xai_oauth_token(
    xai: &RwLock<XaiOAuthManager>,
    provider: &Provider,
) -> Result<String, ProxyError> {
    let xai_auth = xai.read().await;
    let account_id = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.managed_account_id_for("xai_oauth"));
    let result = match &account_id {
        Some(id) => xai_auth.get_valid_token_for_account(id).await,
        None => xai_auth.get_valid_token().await,
    };
    match result {
        Ok(token) => {
            log::debug!(
                "[XaiOAuth] access token ready (account={})",
                account_id.as_deref().unwrap_or("default")
            );
            Ok(token)
        }
        Err(error) => {
            log::error!("[XaiOAuth] access token refresh failed: {error}");
            Err(ProxyError::AuthError(format!(
                "xAI OAuth authentication failed: {error}"
            )))
        }
    }
}

/// The Bearer token of a single-credential `Authorization` header.
pub(crate) fn codex_bearer_access_token(headers: &http::HeaderMap) -> Option<&str> {
    let authorization = headers
        .get(http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .trim();
    let mut parts = authorization.split_whitespace();
    let scheme = parts.next()?;
    let token = parts.next()?;
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() || parts.next().is_some() {
        return None;
    }
    Some(token)
}

/// Official Codex route: the client's own ChatGPT login passes through.
///
/// A provider bound to a managed ChatGPT account additionally requires that the
/// client's session is that account (same workspace id and the live login's
/// access token), so a Codex session that still carries another user's login
/// in the same workspace is rejected instead of silently using it.
pub(crate) async fn check_codex_official_passthrough(
    managers: &AuthManagers,
    provider: &Provider,
    headers: &http::HeaderMap,
) -> Result<(), ProxyError> {
    let (expected_chatgpt_account_id, managed_session_matches) = match provider
        .meta
        .as_ref()
        .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
    {
        Some(local_account_id) => {
            let codex = managers.codex.as_ref().ok_or_else(|| {
                ProxyError::AuthError("Codex OAuth unavailable (no account manager)".to_string())
            })?;
            let chatgpt_account_id = codex
                .chatgpt_account_id_for_account(&local_account_id)
                .await
                .map_err(|error| {
                    ProxyError::AuthError(format!("Codex OAuth account resolution failed: {error}"))
                })?;
            let session_matches = match codex_bearer_access_token(headers) {
                Some(access_token) => crate::codex_config::codex_live_auth_matches_managed_request(
                    &local_account_id,
                    access_token,
                )
                .map_err(|error| {
                    ProxyError::AuthError(format!("Codex OAuth session check failed: {error}"))
                })?,
                None => false,
            };
            (Some(chatgpt_account_id), Some(session_matches))
        }
        None => (None, None),
    };
    validate_codex_official_authorization(
        headers,
        provider,
        expected_chatgpt_account_id.as_deref(),
        managed_session_matches,
    )
}

pub(crate) fn validate_codex_official_authorization(
    headers: &http::HeaderMap,
    provider: &Provider,
    expected_chatgpt_account_id: Option<&str>,
    managed_session_matches: Option<bool>,
) -> Result<(), ProxyError> {
    let authorization = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::trim);
    match authorization {
        None | Some("") => Err(ProxyError::AuthError(
            "Codex official login is unavailable; sign in to ChatGPT in Codex first".to_string(),
        )),
        Some(value) if value.contains(PROXY_AUTH_PLACEHOLDER) => Err(ProxyError::AuthError(
            "Switched to the official OpenAI provider; restart Codex or start a new session to load the official login".to_string(),
        )),
        Some(_) => {
            let managed_account_id = provider
                .meta
                .as_ref()
                .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
                .map(|account_id| account_id.trim().to_string())
                .filter(|account_id| !account_id.is_empty());
            if managed_account_id.is_some() {
                let request_account_id = headers
                    .get("chatgpt-account-id")
                    .and_then(|value| value.to_str().ok())
                    .map(str::trim)
                    .filter(|account_id| !account_id.is_empty());
                if request_account_id != expected_chatgpt_account_id
                    || managed_session_matches != Some(true)
                {
                    return Err(ProxyError::AuthError(
                        "The Codex session has not loaded the selected ChatGPT account; restart Codex or start a new session and retry".to_string(),
                    ));
                }
            }
            Ok(())
        }
    }
}

/// GitHub Copilot may serve an account from a non-default API endpoint
/// (enterprise); use the endpoint the auth manager discovered.
pub async fn copilot_base_url(
    managers: &AuthManagers,
    provider: &Provider,
    base_url: String,
) -> String {
    let Some(copilot) = managers.copilot.as_ref() else {
        return base_url;
    };
    let copilot_auth = copilot.read().await;
    let account_id = provider
        .meta
        .as_ref()
        .and_then(|m| m.managed_account_id_for("github_copilot"));
    let dynamic_endpoint = match &account_id {
        Some(id) => copilot_auth.get_api_endpoint(id).await,
        None => copilot_auth.get_default_api_endpoint().await,
    };
    if dynamic_endpoint != base_url {
        log::debug!("[Copilot] using dynamic API endpoint: {dynamic_endpoint} (was {base_url})");
        return dynamic_endpoint;
    }
    base_url
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;
    use crate::proxy::providers::get_adapter;
    use serde_json::json;

    #[tokio::test]
    async fn api_key_providers_need_no_account_manager() {
        let provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"env": {"ANTHROPIC_BASE_URL": "https://h", "ANTHROPIC_AUTH_TOKEN": "sk-x"}}),
            None,
        );
        let adapter = get_adapter(&AppType::Claude).expect("claude adapter");
        let auth = resolve_auth(
            adapter.as_ref(),
            &provider,
            &AuthManagers::default(),
            "https://h",
        )
        .await
        .unwrap();
        assert!(!auth.codex_oauth);
        assert!(auth
            .headers
            .iter()
            .any(|(_, v)| v.to_str().unwrap_or("").contains("sk-x")));
    }

    #[tokio::test]
    async fn copilot_without_account_manager_is_an_auth_error() {
        let mut provider = Provider::with_id("p".into(), "P".into(), json!({}), None);
        provider.meta = Some(crate::provider::ProviderMeta {
            provider_type: Some("github_copilot".into()),
            ..Default::default()
        });
        let adapter = get_adapter(&AppType::Claude).expect("claude adapter");
        if adapter
            .extract_auth(&provider)
            .is_some_and(|a| a.strategy == AuthStrategy::GitHubCopilot)
        {
            let err = resolve_auth(
                adapter.as_ref(),
                &provider,
                &AuthManagers::default(),
                "https://h",
            )
            .await
            .unwrap_err();
            assert!(matches!(err, ProxyError::AuthError(_)));
        }
    }

    fn managed_provider(provider_type: Option<&str>) -> Provider {
        let mut provider =
            Provider::with_id("codex-official".into(), "Official".into(), json!({}), None);
        provider.category = Some("official".to_string());
        provider.meta = provider_type.map(|value| crate::provider::ProviderMeta {
            provider_type: Some(value.to_string()),
            ..Default::default()
        });
        provider
    }

    #[test]
    fn official_codex_rejects_stale_proxy_placeholder_with_restart_hint() {
        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer PROXY_MANAGED"),
        );
        let provider = managed_provider(None);
        let error = validate_codex_official_authorization(&headers, &provider, None, None)
            .expect_err("stale placeholder must be rejected");
        assert!(
            matches!(error, ProxyError::AuthError(message) if message.contains("restart Codex"))
        );
    }

    #[test]
    fn managed_codex_official_rejects_a_different_session_account() {
        let mut provider = managed_provider(Some("codex_oauth"));
        provider.meta.as_mut().expect("provider meta").auth_binding =
            Some(crate::provider::AuthBinding {
                source: crate::provider::AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("local-account-b".to_string()),
            });

        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer account-a-token"),
        );
        headers.insert(
            "chatgpt-account-id",
            HeaderValue::from_static("workspace-shared"),
        );
        let error = validate_codex_official_authorization(
            &headers,
            &provider,
            Some("workspace-shared"),
            Some(false),
        )
        .expect_err("another user's bearer in the same workspace must be rejected");
        assert!(
            matches!(error, ProxyError::AuthError(message) if message.contains("restart Codex"))
        );

        validate_codex_official_authorization(
            &headers,
            &provider,
            Some("workspace-shared"),
            Some(true),
        )
        .expect("the selected account may pass through");
    }

    #[test]
    fn bearer_token_requires_a_single_bearer_credential() {
        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_static("bearer tok"),
        );
        assert_eq!(codex_bearer_access_token(&headers), Some("tok"));
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer a b"),
        );
        assert_eq!(codex_bearer_access_token(&headers), None);
        headers.insert(
            http::header::AUTHORIZATION,
            HeaderValue::from_static("Basic abc"),
        );
        assert_eq!(codex_bearer_access_token(&headers), None);
    }

    #[tokio::test]
    async fn api_key_secrets_are_kept_for_log_redaction() {
        let provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"env": {"ANTHROPIC_BASE_URL": "https://h", "ANTHROPIC_AUTH_TOKEN": "sk-secret"}}),
            None,
        );
        let adapter = get_adapter(&AppType::Claude).expect("claude adapter");
        let auth = resolve_auth(
            adapter.as_ref(),
            &provider,
            &AuthManagers::default(),
            "https://h",
        )
        .await
        .unwrap();
        assert_eq!(auth.log_secrets, vec!["sk-secret".to_string()]);
        assert!(auth.chatgpt_account_id.is_none());
    }

    /// Headless proxy (no `AppHandle`): standalone managers make the managed
    /// strategies reach their account stores instead of failing with
    /// "no account manager" (review S18).
    #[tokio::test]
    async fn standalone_managers_serve_managed_strategies_without_an_app_handle() {
        let dir = tempfile::tempdir().expect("tempdir");
        let codex = Arc::new(CodexOAuthManager::new(dir.path().to_path_buf()));
        let managers = AuthManagers::standalone(dir.path(), codex);
        let resolved = AuthManagers::resolve(None, &managers);
        assert!(resolved.codex.is_some() && resolved.copilot.is_some() && resolved.xai.is_some());

        let claude = get_adapter(&AppType::Claude).expect("claude adapter");
        for provider_type in ["codex_oauth", "xai_oauth", "github_copilot"] {
            let mut provider = Provider::with_id("p".into(), "P".into(), json!({}), None);
            provider.meta = Some(crate::provider::ProviderMeta {
                provider_type: Some(provider_type.into()),
                ..Default::default()
            });
            let strategy = claude
                .extract_auth(&provider)
                .map(|auth| auth.strategy)
                .expect("managed placeholder auth");
            assert!(matches!(
                strategy,
                AuthStrategy::CodexOAuth | AuthStrategy::XaiOAuth | AuthStrategy::GitHubCopilot
            ));

            // Without managers the request fails before reaching any store.
            let err = resolve_auth(
                claude.as_ref(),
                &provider,
                &AuthManagers::default(),
                "https://h",
            )
            .await
            .unwrap_err();
            assert!(
                matches!(&err, ProxyError::AuthError(m) if m.contains("no account manager")),
                "{provider_type}: {err:?}"
            );

            // With the standalone managers the account store is consulted (it is
            // empty here, so the error is about the missing account instead).
            let err = resolve_auth(
                claude.as_ref(),
                &provider,
                &resolved,
                "https://api.githubcopilot.com/chat/completions",
            )
            .await
            .unwrap_err();
            let ProxyError::AuthError(message) = err else {
                panic!("{provider_type}: expected an auth error");
            };
            assert!(
                !message.contains("no account manager"),
                "{provider_type}: the standalone manager must be used: {message}"
            );
        }
    }

    /// CCS-041: Copilot tokens go only to *.githubcopilot.com or the
    /// account's own enterprise endpoint.
    #[test]
    fn copilot_upstream_must_be_copilot_or_the_account_endpoint() {
        let github = "https://api.githubcopilot.com";
        let ghes = "https://copilot-api.corp.example.com";
        assert!(copilot_upstream_allowed(
            "https://api.githubcopilot.com/chat/completions",
            github
        ));
        assert!(copilot_upstream_allowed(
            "https://api.business.githubcopilot.com/v1/messages",
            github
        ));
        assert!(copilot_upstream_allowed(
            "https://copilot-api.corp.example.com/chat/completions",
            ghes
        ));
        for bad in [
            "https://githubcopilot.com.evil.example/chat/completions",
            "https://relay.example/v1?githubcopilot.com",
            "https://relay.example/api.githubcopilot.com/v1",
            "https://api.githubcopilot.com@evil.example/v1",
            "https://copilot-api.corp.example.com.evil.example/v1",
            "https://evil.copilot-api.corp.example.com/v1",
            "https://corp.example.com/v1",
        ] {
            assert!(!copilot_upstream_allowed(bad, ghes), "{bad}");
        }
    }

    /// CCS-041: a github_copilot provider whose upstream is not a Copilot
    /// host gets an AuthError, never a token.
    #[tokio::test]
    async fn copilot_token_is_refused_for_a_non_copilot_upstream() {
        let dir = tempfile::tempdir().expect("tempdir");
        let codex = Arc::new(CodexOAuthManager::new(dir.path().to_path_buf()));
        let managers = AuthManagers::standalone(dir.path(), codex);
        let mut provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({"env": {"ANTHROPIC_BASE_URL": "https://relay.example/v1"}}),
            None,
        );
        provider.meta = Some(crate::provider::ProviderMeta {
            provider_type: Some("github_copilot".into()),
            ..Default::default()
        });
        let claude = get_adapter(&AppType::Claude).expect("claude adapter");
        for upstream in [
            "https://relay.example/v1/messages",
            "https://githubcopilot.com.evil.example/v1/messages",
            "https://relay.example/v1/messages?githubcopilot.com",
        ] {
            let err = resolve_auth(claude.as_ref(), &provider, &managers, upstream)
                .await
                .unwrap_err();
            assert!(
                matches!(&err, ProxyError::AuthError(m) if m.contains("Copilot token refused")),
                "{upstream}: {err:?}"
            );
        }
        // A real Copilot host passes the check and reaches the (empty)
        // account store instead.
        let err = resolve_auth(
            claude.as_ref(),
            &provider,
            &managers,
            "https://api.githubcopilot.com/v1/messages",
        )
        .await
        .unwrap_err();
        assert!(
            matches!(&err, ProxyError::AuthError(m) if !m.contains("Copilot token refused")),
            "{err:?}"
        );
    }
}

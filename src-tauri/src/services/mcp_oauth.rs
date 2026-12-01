//! Sign-in for OAuth-protected remote MCP servers (EX-04).
//!
//! An http/sse server that answers `401` with a `WWW-Authenticate` challenge
//! shows "needs sign-in" instead of "failed" (`mcp_health`). Signing in
//! follows the MCP authorization flow:
//!
//! 1. protected resource metadata (RFC 9728) from the challenge's
//!    `resource_metadata`, else the well-known URL of the server;
//! 2. authorization server metadata (RFC 8414 / OpenID discovery);
//! 3. dynamic client registration (RFC 7591) for a public client;
//! 4. authorization code + PKCE (S256) in the system browser, with a
//!    one-shot loopback redirect (`http://127.0.0.1:<port>/callback`);
//! 5. token exchange (with `resource`, RFC 8707).
//!
//! The tokens are stored as a `settings` document (`mcp_oauth.<server id>`)
//! whose secrets live in the keychain (SR-01, same as declarative app
//! state). They are only used by CC Switch's own health checks and tool
//! listing; nothing is written into any CLI's config. Tokens are never
//! logged.

use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Digest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::database::Database;
use crate::error::AppError;

/// How long the browser sign-in may take.
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Stored tokens and client of one server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthTokens {
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    pub token_endpoint: String,
    pub resource: String,
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

fn key(server_id: &str) -> String {
    format!("mcp_oauth.{server_id}")
}

fn err(msg: impl Into<String>) -> AppError {
    AppError::Message(msg.into())
}

pub fn load(db: &Database, server_id: &str) -> Option<OAuthTokens> {
    let text = db.get_setting(&key(server_id)).ok().flatten()?;
    let (tokens, plaintext) = crate::secrets::revealed_document::<OAuthTokens>(&text).ok()?;
    if plaintext {
        let _ = save(db, server_id, &tokens);
    }
    Some(tokens)
}

fn save(db: &Database, server_id: &str, tokens: &OAuthTokens) -> Result<(), AppError> {
    let k = key(server_id);
    let old: Vec<String> = db
        .get_setting(&k)
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|v| crate::secrets::collect_refs(&v))
        .unwrap_or_default();
    let value = crate::secrets::protected_value(tokens, &k).map_err(AppError::Message)?;
    let text =
        serde_json::to_string(&value).map_err(|source| AppError::JsonSerialize { source })?;
    db.set_setting(&k, &text)?;
    let new = crate::secrets::collect_refs(&value);
    for r in old.iter().filter(|r| !new.contains(r)) {
        crate::secrets::forget(r);
    }
    Ok(())
}

/// Forget the tokens of a server (and their keychain entries).
pub fn sign_out(db: &Database, server_id: &str) -> Result<(), AppError> {
    let k = key(server_id);
    if let Some(v) = db
        .get_setting(&k)?
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    {
        crate::secrets::forget_json(&v);
    }
    db.delete_setting(&k)
}

/// The access token for health checks, refreshed when it expires within a
/// minute and a refresh token is available. `None` when not signed in.
pub async fn access_token(db: &Database, server_id: &str) -> Option<String> {
    let mut tokens = load(db, server_id)?;
    let now = chrono::Utc::now().timestamp();
    let expiring = tokens.expires_at.is_some_and(|at| at - 60 <= now);
    if expiring {
        if let Some(refresh) = tokens.refresh_token.clone() {
            let mut form = vec![
                ("grant_type", "refresh_token".to_string()),
                ("refresh_token", refresh),
                ("client_id", tokens.client_id.clone()),
                ("resource", tokens.resource.clone()),
            ];
            if let Some(s) = &tokens.client_secret {
                form.push(("client_secret", s.clone()));
            }
            match token_request(&tokens.token_endpoint, &form).await {
                Ok(fresh) => {
                    tokens.access_token = fresh.access_token;
                    if fresh.refresh_token.is_some() {
                        tokens.refresh_token = fresh.refresh_token;
                    }
                    tokens.expires_at = fresh.expires_at;
                    if let Err(e) = save(db, server_id, &tokens) {
                        log::warn!("[mcp-oauth] storing refreshed token failed: {e}");
                    }
                }
                Err(e) => {
                    log::warn!("[mcp-oauth] token refresh for {server_id} failed: {e}");
                    return None;
                }
            }
        }
    }
    Some(tokens.access_token)
}

// ---------------------------------------------------------------------------
// Discovery
// ---------------------------------------------------------------------------

/// `resource_metadata` of a `WWW-Authenticate: Bearer ...` challenge.
pub fn challenge_param(header: &str, name: &str) -> Option<String> {
    let lower = header.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))?;
    let rest = &header[at + name.len() + 1..];
    let value = if let Some(q) = rest.strip_prefix('"') {
        q.split('"').next()?
    } else {
        rest.split([',', ' ']).next()?
    };
    Some(value.to_string())
}

/// Whether a `WWW-Authenticate` header asks for an OAuth bearer token.
pub fn is_bearer_challenge(header: &str) -> bool {
    header
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("bearer")
}

async fn get_json(url: &str) -> Result<Value, String> {
    let resp = super::mcp_health::http_client(url)
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| e.without_url().to_string())
}

fn origin(url: &url::Url) -> String {
    url.origin().ascii_serialization()
}

/// Well-known URL with the path inserted after the well-known segment.
fn well_known(base: &url::Url, suffix: &str) -> String {
    let path = base.path().trim_end_matches('/');
    format!("{}/.well-known/{suffix}{path}", origin(base))
}

#[derive(Debug, Clone)]
struct AuthServer {
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: Option<String>,
}

async fn discover(
    server_url: &str,
    resource_metadata: Option<String>,
) -> Result<AuthServer, String> {
    let mcp = url::Url::parse(server_url).map_err(|e| e.to_string())?;
    let mut candidates = Vec::new();
    if let Some(u) = resource_metadata {
        candidates.push(u);
    }
    candidates.push(well_known(&mcp, "oauth-protected-resource"));
    candidates.push(format!(
        "{}/.well-known/oauth-protected-resource",
        origin(&mcp)
    ));
    let mut issuer = None;
    for c in candidates {
        if let Ok(meta) = get_json(&c).await {
            issuer = meta
                .get("authorization_servers")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .map(str::to_string);
            if issuer.is_some() {
                break;
            }
        }
    }
    // Older servers (MCP 2025-03-26) are their own authorization server.
    let issuer =
        url::Url::parse(&issuer.unwrap_or_else(|| origin(&mcp))).map_err(|e| e.to_string())?;
    for c in [
        well_known(&issuer, "oauth-authorization-server"),
        well_known(&issuer, "openid-configuration"),
        format!("{}/.well-known/oauth-authorization-server", origin(&issuer)),
    ] {
        if let Ok(meta) = get_json(&c).await {
            let s = |k: &str| meta.get(k).and_then(Value::as_str).map(str::to_string);
            if let (Some(a), Some(t)) = (s("authorization_endpoint"), s("token_endpoint")) {
                return Ok(AuthServer {
                    authorization_endpoint: a,
                    token_endpoint: t,
                    registration_endpoint: s("registration_endpoint"),
                });
            }
        }
    }
    let base = origin(&issuer);
    Ok(AuthServer {
        authorization_endpoint: format!("{base}/authorize"),
        token_endpoint: format!("{base}/token"),
        registration_endpoint: Some(format!("{base}/register")),
    })
}

async fn register(endpoint: &str, redirect_uri: &str) -> Result<(String, Option<String>), String> {
    let body = serde_json::json!({
        "client_name": "CC Switch",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let resp = super::mcp_health::http_client(endpoint)
        .post(endpoint)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!("client registration: HTTP {}", resp.status()));
    }
    let v: Value = resp.json().await.map_err(|e| e.without_url().to_string())?;
    let id = v
        .get("client_id")
        .and_then(Value::as_str)
        .ok_or("client registration returned no client_id")?;
    Ok((
        id.to_string(),
        v.get("client_secret")
            .and_then(Value::as_str)
            .map(str::to_string),
    ))
}

struct TokenAnswer {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<i64>,
}

async fn token_request(endpoint: &str, form: &[(&str, String)]) -> Result<TokenAnswer, String> {
    let resp = super::mcp_health::http_client(endpoint)
        .post(endpoint)
        .header("Accept", "application/json")
        .form(form)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let reason = v.get("error").and_then(Value::as_str).unwrap_or("");
        return Err(format!("token endpoint: HTTP {status} {reason}"));
    }
    let access_token = v
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or("token endpoint returned no access_token")?
        .to_string();
    Ok(TokenAnswer {
        access_token,
        refresh_token: v
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string),
        expires_at: v
            .get("expires_in")
            .and_then(Value::as_i64)
            .map(|s| chrono::Utc::now().timestamp() + s),
    })
}

// ---------------------------------------------------------------------------
// Loopback redirect
// ---------------------------------------------------------------------------

const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>CC Switch</title>\
<p style=\"font-family:sans-serif\">Signed in. You can close this window and return to CC Switch.</p>";

/// Wait for `GET /callback?code=…&state=…` on `listener`.
async fn wait_for_code(listener: tokio::net::TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
            let n = sock.read(&mut chunk).await.map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let head = String::from_utf8_lossy(&buf);
        let target = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string();
        let parsed = url::Url::parse(&format!("http://127.0.0.1{target}")).ok();
        let is_callback = parsed.as_ref().is_some_and(|u| u.path() == "/callback");
        let status = if is_callback {
            "200 OK"
        } else {
            "404 Not Found"
        };
        let body = if is_callback { DONE_PAGE } else { "" };
        let _ = sock
            .write_all(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
        let _ = sock.shutdown().await;
        let Some(u) = parsed.filter(|_| is_callback) else {
            continue;
        };
        let q = |k: &str| {
            u.query_pairs()
                .find(|(name, _)| name == k)
                .map(|(_, v)| v.to_string())
        };
        if let Some(e) = q("error") {
            return Err(format!("authorization failed: {e}"));
        }
        if q("state").as_deref() != Some(state) {
            return Err("authorization answer has the wrong state".into());
        }
        return q("code").ok_or_else(|| "authorization answer has no code".to_string());
    }
}

fn pkce_pair() -> (String, String) {
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// Probe the server without credentials: `Some(challenge)` when it asks
/// for an OAuth bearer token.
pub async fn probe(server_url: &str) -> Option<String> {
    let resp = super::mcp_health::http_client(server_url)
        .post(server_url)
        .header("Accept", "application/json, text/event-stream")
        .json(&serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .send()
        .await
        .ok()?;
    if resp.status() != reqwest::StatusCode::UNAUTHORIZED {
        return None;
    }
    resp.headers()
        .get("www-authenticate")
        .and_then(|v| v.to_str().ok())
        .filter(|h| is_bearer_challenge(h))
        .map(str::to_string)
}

/// Run the browser sign-in for a configured http/sse server. `open` gets
/// the authorization URL (the app opens the system browser).
pub async fn sign_in<F>(
    db: &Database,
    server_id: &str,
    open: F,
    timeout: Duration,
) -> Result<(), AppError>
where
    F: FnOnce(String) -> Result<(), String>,
{
    let server = db
        .get_all_mcp_servers()?
        .shift_remove(server_id)
        .ok_or_else(|| AppError::InvalidInput(format!("MCP server '{server_id}' not found")))?;
    let url = server
        .server
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::InvalidInput("only remote (http/sse) servers sign in".into()))?
        .to_string();
    let challenge = probe(&url).await;
    let resource_metadata = challenge
        .as_deref()
        .and_then(|h| challenge_param(h, "resource_metadata"));
    let scope = challenge
        .as_deref()
        .and_then(|h| challenge_param(h, "scope"));
    let auth = discover(&url, resource_metadata).await.map_err(err)?;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| err(format!("cannot open the sign-in callback: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| err(e.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let registration = auth
        .registration_endpoint
        .as_deref()
        .ok_or_else(|| err("the server does not support dynamic client registration"))?;
    let (client_id, client_secret) = register(registration, &redirect_uri).await.map_err(err)?;

    let (verifier, code_challenge) = pkce_pair();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let mut authorize =
        url::Url::parse(&auth.authorization_endpoint).map_err(|e| err(e.to_string()))?;
    {
        let mut q = authorize.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("resource", &url);
        if let Some(s) = &scope {
            q.append_pair("scope", s);
        }
    }
    open(authorize.to_string()).map_err(err)?;
    let code = tokio::time::timeout(timeout, wait_for_code(listener, &state))
        .await
        .map_err(|_| err("sign-in timed out"))?
        .map_err(err)?;

    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id.clone()),
        ("code_verifier", verifier),
        ("resource", url.clone()),
    ];
    if let Some(s) = &client_secret {
        form.push(("client_secret", s.clone()));
    }
    let answer = token_request(&auth.token_endpoint, &form)
        .await
        .map_err(err)?;
    save(
        db,
        server_id,
        &OAuthTokens {
            client_id,
            client_secret,
            token_endpoint: auth.token_endpoint,
            resource: url,
            access_token: answer.access_token,
            refresh_token: answer.refresh_token,
            expires_at: answer.expires_at,
        },
    )
}

#[cfg(test)]
#[path = "mcp_oauth_tests.rs"]
mod tests;

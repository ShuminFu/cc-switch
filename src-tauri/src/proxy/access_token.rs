//! FEAT-03: proxy access tokens.
//!
//! Every request to the local proxy must carry a valid token:
//!
//! - **Install token**: one per installation, stored in the `settings` table.
//!   Proxy takeover writes it into each client's config as that client's API
//!   key (instead of the old fixed `PROXY_MANAGED` placeholder), so Claude
//!   Code, Codex, Gemini CLI and Grok Build send it automatically. Codex on the
//!   official ChatGPT login keeps its own `Authorization`, so takeover also
//!   adds an `x-cc-switch-token` header to its provider table.
//! - **Client tokens**: optional named tokens for other devices on the LAN,
//!   accepted only while "allow LAN clients" is on, and revocable one by one.
//!
//! The install token keeps the `PROXY_MANAGED-` prefix so code that recognises
//! CC Switch's takeover values in live configs (recovery, backfill filters,
//! the forwarder's "never send upstream" guard) keeps working.

use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

use crate::database::Database;
use crate::error::AppError;

/// Legacy fixed placeholder written by takeover before FEAT-03.
pub const LEGACY_PLACEHOLDER: &str = "PROXY_MANAGED";
/// Header any client may use to present a token explicitly.
pub const TOKEN_HEADER: &str = "x-cc-switch-token";

const ACCESS_TOKEN_KEY: &str = "proxy_access_token";
const CLIENT_TOKENS_KEY: &str = "proxy_client_tokens";
const ALLOW_LAN_KEY: &str = "proxy_allow_lan_clients";
/// Pre-FEAT-03 single LAN token; migrated into the client-token list.
const LEGACY_LAN_TOKEN_KEY: &str = "proxy_lan_access_token";

/// `settings` keys that belong to this installation and are never synced
/// (SEC-08): importing another device's values would break taken-over clients
/// (401), switch LAN access (or its HTTPS listener) on, or replace the
/// Claude Desktop gateway token this machine's Desktop config carries.
pub const DEVICE_LOCAL_SETTING_KEYS: &[&str] = &[
    ACCESS_TOKEN_KEY,
    CLIENT_TOKENS_KEY,
    ALLOW_LAN_KEY,
    LEGACY_LAN_TOKEN_KEY,
    crate::claude_desktop_config::GATEWAY_TOKEN_SETTING_KEY,
    super::lan_tls::TLS_ENABLED_KEY,
    super::lan_tls::TLS_PORT_KEY,
];

/// In-memory copy of the install token, for the synchronous takeover writers.
static INSTALL_TOKEN: RwLock<Option<String>> = RwLock::new(None);

/// A named token for one other device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClientToken {
    pub id: String,
    pub name: String,
    pub token: String,
    pub created_at: i64,
    /// SEC-09: when this device last used the proxy (since the app started;
    /// not stored).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
    /// SEC-09: the address that last used this token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_peer: Option<String>,
}

/// SEC-09: last use of each client token in this process, by token value.
static CLIENT_TOKEN_USE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, (i64, String)>>,
> = std::sync::LazyLock::new(Default::default);

/// Remember that a request from `peer` was accepted with one of `presented`.
pub(crate) fn record_client_use(presented: &[String], peer: std::net::IpAddr) {
    let now = chrono::Utc::now().timestamp();
    let mut uses = CLIENT_TOKEN_USE.lock().unwrap_or_else(|p| p.into_inner());
    for token in presented.iter().filter(|t| !is_proxy_token(t)) {
        uses.insert(token.clone(), (now, peer.to_string()));
    }
}

fn with_last_use(mut tokens: Vec<ClientToken>) -> Vec<ClientToken> {
    let uses = CLIENT_TOKEN_USE.lock().unwrap_or_else(|p| p.into_inner());
    for token in &mut tokens {
        if let Some((at, peer)) = uses.get(&token.token) {
            token.last_used_at = Some(*at);
            token.last_peer = Some(peer.clone());
        }
    }
    tokens
}

/// Whether `value` is a CC Switch proxy token (current or legacy placeholder),
/// i.e. something takeover wrote and that must never be treated as a real key.
pub fn is_proxy_token(value: &str) -> bool {
    let v = value.trim();
    v == LEGACY_PLACEHOLDER || v.starts_with("PROXY_MANAGED-")
}

fn new_install_token() -> String {
    format!(
        "PROXY_MANAGED-{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn new_client_token() -> String {
    format!("ccs-client-{}", uuid::Uuid::new_v4().simple())
}

fn cache(token: &str) {
    // Unit tests run in parallel against many throwaway databases; keep the
    // process-wide value fixed (legacy placeholder) so they stay independent.
    if cfg!(test) {
        return;
    }
    if let Ok(mut guard) = INSTALL_TOKEN.write() {
        *guard = Some(token.to_string());
    }
}

/// Load (creating if needed) the install token and cache it. Also migrates the
/// pre-FEAT-03 single LAN token into a named client token.
pub fn init(db: &Database) -> Result<String, AppError> {
    let token = get_or_create_install_token(db)?;
    if let Some(legacy) = db.get_setting(LEGACY_LAN_TOKEN_KEY)? {
        let legacy = legacy.trim().to_string();
        if !legacy.is_empty() {
            let mut clients = list_client_tokens(db)?;
            if !clients.iter().any(|c| c.token == legacy) {
                clients.push(ClientToken {
                    id: uuid::Uuid::new_v4().simple().to_string(),
                    name: "LAN".to_string(),
                    token: legacy,
                    created_at: chrono::Utc::now().timestamp(),
                    last_used_at: None,
                    last_peer: None,
                });
                save_client_tokens(db, &clients)?;
                // Users who had a LAN token had LAN access configured.
                db.set_setting(ALLOW_LAN_KEY, "true")?;
            }
        }
        db.delete_setting(LEGACY_LAN_TOKEN_KEY)?;
    }
    Ok(token)
}

pub fn get_or_create_install_token(db: &Database) -> Result<String, AppError> {
    if let Some(token) = db.get_setting(ACCESS_TOKEN_KEY)? {
        let trimmed = token.trim();
        if trimmed.starts_with("PROXY_MANAGED-") {
            cache(trimmed);
            return Ok(trimmed.to_string());
        }
    }
    regenerate_install_token(db)
}

/// Rotate the install token. Callers must re-apply takeover so live configs
/// pick up the new value.
pub fn regenerate_install_token(db: &Database) -> Result<String, AppError> {
    let token = new_install_token();
    db.set_setting(ACCESS_TOKEN_KEY, &token)?;
    cache(&token);
    Ok(token)
}

/// The install token for takeover writers. Falls back to the legacy
/// placeholder only before [`init`] ran (e.g. isolated unit tests).
pub fn install_token() -> String {
    INSTALL_TOKEN
        .read()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| LEGACY_PLACEHOLDER.to_string())
}

pub fn lan_clients_enabled(db: &Database) -> bool {
    db.get_setting(ALLOW_LAN_KEY)
        .ok()
        .flatten()
        .is_some_and(|v| v == "true")
}

pub fn set_lan_clients_enabled(db: &Database, enabled: bool) -> Result<(), AppError> {
    db.set_setting(ALLOW_LAN_KEY, if enabled { "true" } else { "false" })
}

/// Client tokens with their last use in this session (SEC-09), for the UI.
pub fn list_client_tokens_with_usage(db: &Database) -> Result<Vec<ClientToken>, AppError> {
    list_client_tokens(db).map(with_last_use)
}

pub fn list_client_tokens(db: &Database) -> Result<Vec<ClientToken>, AppError> {
    Ok(db
        .get_setting(CLIENT_TOKENS_KEY)?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

fn save_client_tokens(db: &Database, tokens: &[ClientToken]) -> Result<(), AppError> {
    db.set_setting(
        CLIENT_TOKENS_KEY,
        &crate::database::to_json_string(&tokens)?,
    )
}

pub fn create_client_token(db: &Database, name: &str) -> Result<ClientToken, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::InvalidInput(
            "device name is required".to_string(),
        ));
    }
    let mut tokens = list_client_tokens(db)?;
    let created = ClientToken {
        id: uuid::Uuid::new_v4().simple().to_string(),
        name: name.chars().take(64).collect(),
        token: new_client_token(),
        created_at: chrono::Utc::now().timestamp(),
        last_used_at: None,
        last_peer: None,
    };
    tokens.push(created.clone());
    save_client_tokens(db, &tokens)?;
    Ok(created)
}

pub fn revoke_client_token(db: &Database, id: &str) -> Result<(), AppError> {
    let mut tokens = list_client_tokens(db)?;
    tokens.retain(|t| t.id != id);
    save_client_tokens(db, &tokens)
}

/// Every token value the request presents, from any of the places clients
/// put API keys: `x-cc-switch-token`, `Authorization: Bearer`, `x-api-key`,
/// `x-goog-api-key`, or a `key=` query parameter (Gemini).
pub fn presented_tokens(headers: &HeaderMap, query: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for name in [TOKEN_HEADER, "x-api-key", "x-goog-api-key"] {
        for v in headers.get_all(name) {
            if let Ok(s) = v.to_str() {
                out.push(s.trim().to_string());
            }
        }
    }
    for v in headers.get_all(axum::http::header::AUTHORIZATION) {
        if let Ok(s) = v.to_str() {
            let s = s.trim();
            let token = s
                .strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
                .unwrap_or(s);
            out.push(token.trim().to_string());
        }
    }
    if let Some(query) = query {
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            if k == "key" {
                out.push(v.trim().to_string());
            }
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

/// Tokens accepted for a request, given where it comes from.
pub struct AcceptedTokens {
    pub install: String,
    pub clients: Vec<String>,
    pub lan_enabled: bool,
}

impl AcceptedTokens {
    pub fn load(db: &Database) -> Self {
        Self {
            install: get_or_create_install_token(db).unwrap_or_default(),
            clients: list_client_tokens(db)
                .unwrap_or_default()
                .into_iter()
                .map(|t| t.token)
                .collect(),
            lan_enabled: lan_clients_enabled(db),
        }
    }
}

/// Why a request was refused by the token check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenRejection {
    /// No valid token was presented.
    Missing,
    /// The request came from another device while LAN clients are disabled.
    LanDisabled,
}

/// Decide whether a request may use the proxy.
///
/// - From this machine: the install token or any client token.
/// - From another device: only while LAN clients are allowed, with a client
///   token (or the install token).
pub fn check(
    presented: &[String],
    remote_peer: bool,
    accepted: &AcceptedTokens,
) -> Result<(), TokenRejection> {
    if remote_peer && !accepted.lan_enabled {
        return Err(TokenRejection::LanDisabled);
    }
    let matches = |candidate: &str| {
        !candidate.is_empty()
            && presented
                .iter()
                .any(|p| super::request_guard::constant_time_eq(p.as_bytes(), candidate.as_bytes()))
    };
    if matches(&accepted.install) || accepted.clients.iter().any(|c| matches(c)) {
        Ok(())
    } else {
        Err(TokenRejection::Missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(
                axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        h
    }

    fn accepted(lan: bool) -> AcceptedTokens {
        AcceptedTokens {
            install: "PROXY_MANAGED-abc".into(),
            clients: vec!["ccs-client-1".into()],
            lan_enabled: lan,
        }
    }

    #[test]
    fn token_is_read_from_every_client_auth_location() {
        for (h, q) in [
            (
                headers(&[("authorization", "Bearer PROXY_MANAGED-abc")]),
                None,
            ),
            (headers(&[("x-api-key", "PROXY_MANAGED-abc")]), None),
            (headers(&[("x-goog-api-key", "PROXY_MANAGED-abc")]), None),
            (headers(&[("x-cc-switch-token", "PROXY_MANAGED-abc")]), None),
            (headers(&[]), Some("alt=sse&key=PROXY_MANAGED-abc")),
        ] {
            let p = presented_tokens(&h, q);
            assert_eq!(check(&p, false, &accepted(false)), Ok(()), "{h:?} {q:?}");
        }
    }

    #[test]
    fn requests_without_a_valid_token_are_refused() {
        let none = presented_tokens(&headers(&[]), None);
        assert_eq!(
            check(&none, false, &accepted(true)),
            Err(TokenRejection::Missing)
        );
        let legacy = presented_tokens(&headers(&[("x-api-key", "PROXY_MANAGED")]), None);
        assert_eq!(
            check(&legacy, false, &accepted(true)),
            Err(TokenRejection::Missing)
        );
        let wrong = presented_tokens(&headers(&[("authorization", "Bearer sk-real")]), None);
        assert_eq!(
            check(&wrong, false, &accepted(true)),
            Err(TokenRejection::Missing)
        );
    }

    #[test]
    fn lan_clients_need_the_toggle_and_a_token() {
        let client = presented_tokens(&headers(&[("x-cc-switch-token", "ccs-client-1")]), None);
        assert_eq!(
            check(&client, true, &accepted(false)),
            Err(TokenRejection::LanDisabled)
        );
        assert_eq!(check(&client, true, &accepted(true)), Ok(()));
        let none = presented_tokens(&headers(&[]), None);
        assert_eq!(
            check(&none, true, &accepted(true)),
            Err(TokenRejection::Missing)
        );
    }

    #[test]
    fn codex_official_login_passes_with_the_extra_header() {
        // Authorization carries the ChatGPT login; the token rides alongside.
        let h = headers(&[
            ("authorization", "Bearer eyJhbGciOi..."),
            ("x-cc-switch-token", "PROXY_MANAGED-abc"),
        ]);
        assert_eq!(
            check(&presented_tokens(&h, None), false, &accepted(false)),
            Ok(())
        );
    }

    #[test]
    fn proxy_token_recognition() {
        assert!(is_proxy_token("PROXY_MANAGED"));
        assert!(is_proxy_token("PROXY_MANAGED-0123"));
        assert!(!is_proxy_token("sk-PROXY_MANAGED"));
        assert!(!is_proxy_token(""));
    }

    #[test]
    fn install_and_client_tokens_persist_and_rotate() {
        let db = Database::memory().unwrap();
        let a = get_or_create_install_token(&db).unwrap();
        assert!(a.starts_with("PROXY_MANAGED-") && a.len() > 40);
        assert_eq!(get_or_create_install_token(&db).unwrap(), a);
        let b = regenerate_install_token(&db).unwrap();
        assert_ne!(a, b);
        assert_eq!(get_or_create_install_token(&db).unwrap(), b);

        let c = create_client_token(&db, "Laptop").unwrap();
        assert_eq!(list_client_tokens(&db).unwrap(), vec![c.clone()]);
        revoke_client_token(&db, &c.id).unwrap();
        assert!(list_client_tokens(&db).unwrap().is_empty());
    }

    #[test]
    fn legacy_lan_token_is_migrated_to_a_client_token() {
        let db = Database::memory().unwrap();
        db.set_setting(LEGACY_LAN_TOKEN_KEY, "ccs-lan-old").unwrap();
        init(&db).unwrap();
        let clients = list_client_tokens(&db).unwrap();
        assert_eq!(clients.len(), 1);
        assert_eq!(clients[0].token, "ccs-lan-old");
        assert!(lan_clients_enabled(&db));
        assert_eq!(db.get_setting(LEGACY_LAN_TOKEN_KEY).unwrap(), None);
    }
}

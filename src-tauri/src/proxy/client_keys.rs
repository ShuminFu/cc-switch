//! Named client keys for remote access (MO-05) and phone pairing (MO-06).
//!
//! A key is `ccsk_` + 43 base64url characters (256 random bits). Only its
//! SHA-256 is stored; a fast hash is enough because keys are random, not
//! passwords. Scopes:
//!
//! * `proxy`: call the model APIs through the proxy;
//! * `read`: the web dashboard and `/status`, `/metrics`;
//! * `control`: dashboard actions (switch provider, pause, acknowledge).
//!
//! The per-install token of SEC-05 keeps working as a key named `legacy`
//! (`proxy` + `read`). Revoking it disables it for good (until rotated).

use base64::Engine;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::access::constant_time_eq;
use crate::database::dao::client_keys::ClientKeyRecord;
use crate::database::Database;
use crate::error::AppError;

pub const KEY_PREFIX: &str = "ccsk_";
/// Name and id of the SEC-05 token in the key list.
pub const LEGACY_NAME: &str = "legacy";
/// `"true"` once the user revoked the legacy token.
pub const LEGACY_REVOKED_SETTING: &str = "proxy_remote_access_token_revoked";
/// Unused pairing keys expire after this many seconds (MO-06).
pub const PAIRING_TTL_SECS: i64 = 600;
/// `last_used_at` is written at most this often per key.
const TOUCH_INTERVAL_SECS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Proxy,
    Read,
    Control,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::Proxy, Scope::Read, Scope::Control];

    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Proxy => "proxy",
            Scope::Read => "read",
            Scope::Control => "control",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s.trim())
    }
}

/// How the client proved who it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthSource {
    /// A loopback peer (trusted like any local program).
    Local,
    /// `Authorization`, `x-api-key`, ... or the Gemini `key` query.
    Header,
    /// The dashboard's session cookie (needs CSRF protection).
    Cookie,
}

/// The authenticated client of one request (in the request extensions).
#[derive(Debug, Clone)]
pub struct ClientIdentity {
    /// Key name (`local` for loopback peers).
    pub name: String,
    pub scopes: Vec<Scope>,
    pub source: AuthSource,
    /// Secret-derived seed of the CSRF token (never sent as is).
    csrf_seed: String,
}

impl ClientIdentity {
    pub fn local() -> Self {
        Self {
            name: "local".into(),
            scopes: Scope::ALL.to_vec(),
            source: AuthSource::Local,
            csrf_seed: format!("local:{}", process_secret()),
        }
    }

    pub fn is_local(&self) -> bool {
        self.source == AuthSource::Local
    }

    pub fn has(&self, scope: Scope) -> bool {
        self.scopes.contains(&scope)
    }

    /// The key name stored on usage rows (`None` for local clients).
    pub fn key_name(&self) -> Option<&str> {
        (!self.is_local()).then_some(self.name.as_str())
    }

    /// Token the dashboard must echo in `x-ccs-csrf` for actions.
    pub fn csrf_token(&self) -> String {
        hash_key(&format!("ccs-csrf:{}", self.csrf_seed))
    }

    pub fn scope_names(&self) -> Vec<&'static str> {
        self.scopes.iter().map(|s| s.as_str()).collect()
    }
}

/// Random per process; keeps local CSRF tokens unpredictable.
fn process_secret() -> &'static str {
    static SECRET: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SECRET.get_or_init(random_token)
}

fn random_token() -> String {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn generate_key() -> String {
    format!("{KEY_PREFIX}{}", random_token())
}

/// Hex SHA-256 of a key (what the database stores).
pub fn hash_key(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A key as created: the plain key is returned exactly once.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedClientKey {
    pub record: ClientKeyRecord,
    pub key: String,
}

fn validate_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(AppError::localized(
            "client_keys.invalid_name",
            "密钥名称须为 1–64 个可见字符",
            "Key names must be 1–64 visible characters",
        ));
    }
    if name.eq_ignore_ascii_case(LEGACY_NAME) || name.eq_ignore_ascii_case("local") {
        return Err(AppError::localized(
            "client_keys.name_taken",
            "该名称已被使用",
            "That name is already in use",
        ));
    }
    Ok(name.to_string())
}

fn parse_scopes(scopes: &[String]) -> Result<Vec<Scope>, AppError> {
    let mut out = Vec::new();
    for s in scopes {
        let scope = Scope::parse(s).ok_or_else(|| {
            AppError::localized(
                "client_keys.invalid_scope",
                format!("未知的权限范围: {s}"),
                format!("Unknown scope: {s}"),
            )
        })?;
        if !out.contains(&scope) {
            out.push(scope);
        }
    }
    if out.is_empty() {
        return Err(AppError::localized(
            "client_keys.invalid_scope",
            "至少选择一个权限范围",
            "Choose at least one scope",
        ));
    }
    Ok(out)
}

fn insert(
    db: &Database,
    name: String,
    scopes: Vec<Scope>,
    pairing: bool,
) -> Result<CreatedClientKey, AppError> {
    let now = now();
    if db.client_key_name_taken(&name, now)? {
        return Err(AppError::localized(
            "client_keys.name_taken",
            "该名称已被使用",
            "That name is already in use",
        ));
    }
    let key = generate_key();
    let record = ClientKeyRecord {
        id: uuid::Uuid::new_v4().simple().to_string(),
        name,
        key_prefix: key.chars().take(KEY_PREFIX.len() + 4).collect(),
        scopes: scopes.iter().map(|s| s.as_str().to_string()).collect(),
        created_at: now,
        last_used_at: None,
        revoked_at: None,
        expires_at: pairing.then_some(now + PAIRING_TTL_SECS),
        device_label: None,
        pairing,
    };
    db.insert_client_key(&record, &hash_key(&key))?;
    log::info!(
        "[client-keys] created key '{}' ({})",
        record.name,
        record.scopes.join(",")
    );
    Ok(CreatedClientKey { record, key })
}

pub fn create_key(
    db: &Database,
    name: &str,
    scopes: &[String],
) -> Result<CreatedClientKey, AppError> {
    insert(db, validate_name(name)?, parse_scopes(scopes)?, false)
}

/// MO-06: a `read` key that expires after [`PAIRING_TTL_SECS`] unless used.
pub fn create_pairing_key(db: &Database) -> Result<CreatedClientKey, AppError> {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    insert(db, format!("Phone {stamp}"), vec![Scope::Read], true)
}

fn legacy_token(db: &Database) -> Option<String> {
    if legacy_revoked(db) {
        return None;
    }
    db.get_setting(super::access::REMOTE_ACCESS_TOKEN_SETTING_KEY)
        .ok()
        .flatten()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Read without the settings cache, so a revocation made by another
/// process (desktop app vs. headless service) applies at once.
pub fn legacy_revoked(db: &Database) -> bool {
    db.get_setting_uncached(LEGACY_REVOKED_SETTING)
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
}

/// Every key except pairing keys that expired unused; the legacy token
/// is listed as a key named `legacy` while it exists.
pub fn list_keys(db: &Database) -> Result<Vec<ClientKeyRecord>, AppError> {
    let now = now();
    db.purge_expired_client_keys(now)?;
    let mut keys = db.list_client_keys()?;
    if legacy_token(db).is_some() {
        keys.push(ClientKeyRecord {
            id: LEGACY_NAME.into(),
            name: LEGACY_NAME.into(),
            key_prefix: "ccs-remote-".into(),
            scopes: vec!["proxy".into(), "read".into()],
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
            expires_at: None,
            device_label: None,
            pairing: false,
        });
    }
    Ok(keys)
}

pub fn revoke_key(db: &Database, id: &str) -> Result<(), AppError> {
    if id == LEGACY_NAME {
        db.set_setting(LEGACY_REVOKED_SETTING, "true")?;
        db.set_setting(super::access::REMOTE_ACCESS_TOKEN_SETTING_KEY, "")?;
        log::info!("[client-keys] revoked the legacy access token");
        return Ok(());
    }
    if !db.revoke_client_key(id, now())? {
        return Err(AppError::localized(
            "client_keys.not_found",
            "找不到该密钥",
            "Key not found",
        ));
    }
    log::info!("[client-keys] revoked key {id}");
    Ok(())
}

/// Short, printable label of the device behind a `User-Agent`.
pub fn device_label(user_agent: Option<&str>) -> Option<String> {
    let ua = user_agent?.trim();
    if ua.is_empty() {
        return None;
    }
    let device = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Macintosh", "Mac"),
        ("Windows", "Windows"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(needle, _)| ua.contains(needle))
    .map(|(_, label)| *label);
    let browser = [
        ("Edg/", "Edge"),
        ("Firefox/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
        ("curl/", "curl"),
    ]
    .iter()
    .find(|(needle, _)| ua.contains(needle))
    .map(|(_, label)| *label);
    let label = match (device, browser) {
        (Some(d), Some(b)) => format!("{d} · {b}"),
        (Some(d), None) => d.to_string(),
        (None, Some(b)) => b.to_string(),
        (None, None) => ua
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect::<String>(),
    };
    Some(label)
}

/// A credential the client presented, and where it came from.
pub struct Presented {
    pub value: String,
    pub source: AuthSource,
}

/// Resolve presented credentials to a client. `user_agent` labels a
/// pairing key on its first use.
pub fn authenticate(
    db: &Database,
    presented: &[Presented],
    user_agent: Option<&str>,
) -> Option<ClientIdentity> {
    let now = now();
    let mut legacy: Option<Option<String>> = None;
    for p in presented {
        let value = p.value.trim();
        if value.is_empty() {
            continue;
        }
        if value.starts_with(KEY_PREFIX) {
            let hash = hash_key(value);
            let Ok(Some(record)) = db.find_client_key_by_hash(&hash) else {
                continue;
            };
            if !record.is_active(now) {
                continue;
            }
            let first_pairing_use = record.pairing && record.last_used_at.is_none();
            if first_pairing_use
                || record
                    .last_used_at
                    .is_none_or(|t| now - t >= TOUCH_INTERVAL_SECS)
            {
                let label = first_pairing_use
                    .then(|| device_label(user_agent))
                    .flatten();
                if let Err(e) = db.touch_client_key(&record.id, now, label.as_deref()) {
                    log::debug!("[client-keys] could not record key use: {e}");
                }
            }
            return Some(ClientIdentity {
                name: record.name.clone(),
                scopes: record
                    .scopes
                    .iter()
                    .filter_map(|s| Scope::parse(s))
                    .collect(),
                source: p.source,
                csrf_seed: format!("key:{hash}"),
            });
        }
        let token = legacy.get_or_insert_with(|| legacy_token(db));
        if let Some(token) = token {
            if constant_time_eq(value.as_bytes(), token.as_bytes()) {
                return Some(ClientIdentity {
                    name: LEGACY_NAME.into(),
                    scopes: vec![Scope::Proxy, Scope::Read],
                    source: p.source,
                    csrf_seed: format!("legacy:{}", hash_key(token)),
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(v: &str) -> Vec<Presented> {
        vec![Presented {
            value: v.into(),
            source: AuthSource::Header,
        }]
    }

    #[test]
    fn keys_are_hashed_scoped_and_revocable() {
        let db = Database::memory().unwrap();
        let created = create_key(&db, "laptop", &["proxy".into(), "read".into()]).unwrap();
        assert!(created.key.starts_with(KEY_PREFIX));
        assert_eq!(created.key.len(), KEY_PREFIX.len() + 43);
        // Only the hash is stored.
        let stored: String = {
            let conn = db.conn.lock().unwrap();
            conn.query_row("SELECT key_hash FROM proxy_client_keys", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(stored, hash_key(&created.key));
        assert!(!stored.contains(&created.key));

        let id = authenticate(&db, &header(&created.key), None).expect("valid");
        assert_eq!(id.name, "laptop");
        assert!(id.has(Scope::Proxy) && id.has(Scope::Read) && !id.has(Scope::Control));
        assert!(authenticate(&db, &header("ccsk_wrong"), None).is_none());

        // Names are unique among active keys; bad input is rejected.
        assert!(create_key(&db, "Laptop", &["proxy".into()]).is_err());
        assert!(create_key(&db, "x", &["admin".into()]).is_err());
        assert!(create_key(&db, "x", &[]).is_err());
        assert!(create_key(&db, "  ", &["proxy".into()]).is_err());
        assert!(create_key(&db, "legacy", &["proxy".into()]).is_err());

        revoke_key(&db, &created.record.id).unwrap();
        assert!(authenticate(&db, &header(&created.key), None).is_none());
        assert!(revoke_key(&db, &created.record.id).is_err());
        // The name can be reused once revoked.
        create_key(&db, "laptop", &["proxy".into()]).unwrap();
    }

    #[test]
    fn legacy_token_is_a_key_named_legacy_until_revoked() {
        let db = Database::memory().unwrap();
        let token = super::super::access::get_or_create_remote_access_token(&db).unwrap();
        let id = authenticate(&db, &header(&token), None).expect("legacy works");
        assert_eq!(id.name, LEGACY_NAME);
        assert!(id.has(Scope::Proxy) && id.has(Scope::Read) && !id.has(Scope::Control));
        assert!(list_keys(&db).unwrap().iter().any(|k| k.id == LEGACY_NAME));

        revoke_key(&db, LEGACY_NAME).unwrap();
        assert!(authenticate(&db, &header(&token), None).is_none());
        assert!(!list_keys(&db).unwrap().iter().any(|k| k.id == LEGACY_NAME));
        assert!(legacy_revoked(&db));
    }

    #[test]
    fn pairing_keys_expire_unused_and_record_the_device() {
        let db = Database::memory().unwrap();
        let unused = create_pairing_key(&db).unwrap();
        assert_eq!(unused.record.scopes, vec!["read"]);
        let expires = unused.record.expires_at.unwrap();
        assert_eq!(expires - unused.record.created_at, PAIRING_TTL_SECS);

        // Ten minutes later the unused key is gone.
        db.purge_expired_client_keys(expires).unwrap();
        assert!(db.get_client_key(&unused.record.id).unwrap().is_none());

        let used = create_pairing_key(&db).unwrap();
        let ua = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Version/18.0 Mobile/15E148 Safari/604.1";
        authenticate(&db, &header(&used.key), Some(ua)).expect("first use");
        let record = db.get_client_key(&used.record.id).unwrap().unwrap();
        assert_eq!(record.expires_at, None, "used pairing keys stop expiring");
        assert_eq!(record.device_label.as_deref(), Some("iPhone · Safari"));
        // Still listed (and valid) long after the pairing window.
        db.purge_expired_client_keys(expires + 3600).unwrap();
        let listed = list_keys(&db).unwrap();
        assert!(listed.iter().any(
            |k| k.id == used.record.id && k.device_label.as_deref() == Some("iPhone · Safari")
        ));
    }

    #[test]
    fn csrf_tokens_differ_per_key_and_hide_the_seed() {
        let db = Database::memory().unwrap();
        let a = create_key(&db, "a", &["control".into()]).unwrap();
        let b = create_key(&db, "b", &["control".into()]).unwrap();
        let ia = authenticate(&db, &header(&a.key), None).unwrap();
        let ib = authenticate(&db, &header(&b.key), None).unwrap();
        assert_ne!(ia.csrf_token(), ib.csrf_token());
        assert!(!ia.csrf_token().contains(&hash_key(&a.key)));
        assert_eq!(ClientIdentity::local().csrf_token().len(), 64);
    }

    #[test]
    fn device_labels_are_short() {
        assert_eq!(
            device_label(Some(
                "Mozilla/5.0 (Linux; Android 14) Chrome/120 Mobile Safari/537.36"
            ))
            .as_deref(),
            Some("Android · Chrome")
        );
        assert_eq!(device_label(Some("")), None);
        assert_eq!(device_label(None), None);
    }
}

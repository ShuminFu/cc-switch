//! Inbound API keys: who is calling the proxy (CCS-711).
//!
//! Generalises the Claude Desktop gateway token to every route. A key is a
//! `ccsk-…` secret the client sends as its API key (`x-api-key`,
//! `Authorization: Bearer`, `x-goog-api-key`, Gemini's `?key=`) or in the
//! dedicated `x-cc-switch-key` header (for clients whose own credential must
//! pass through, such as the official Codex login). Keys:
//!
//! * attribute usage (`proxy_request_logs.inbound_key_id`);
//! * carry optional daily / monthly budgets (USD) and a model allowlist;
//! * are required for every non-local caller once the proxy listens on a
//!   non-loopback address — a bind that is refused while no key exists
//!   (CCS-401). Callers on this machine that address the proxy by a
//!   loopback name keep working without a key.
//!
//! The ingress middleware validates keys against an in-memory snapshot
//! ([`reload`] at start and after every change); spend counters are seeded
//! from the database on first use, so budgets survive restarts.

use crate::database::Database;
use crate::database::InboundKeyRecord;
use chrono::{Datelike, Local, TimeZone};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// Prefix of every inbound key.
pub const KEY_PREFIX: &str = "ccsk-";
/// Header that carries an inbound key next to the client's own credential.
pub const KEY_HEADER: &str = "x-cc-switch-key";
/// Characters of a key kept for display.
const DISPLAY_PREFIX_LEN: usize = 12;

/// A new random key: `ccsk-` + 48 hex characters (192 bits).
pub fn generate_secret() -> String {
    let mut s = String::from(KEY_PREFIX);
    while s.len() < KEY_PREFIX.len() + 48 {
        s.push_str(&uuid::Uuid::new_v4().simple().to_string());
    }
    s.truncate(KEY_PREFIX.len() + 48);
    s
}

/// SHA-256 hex digest of a key (what the database stores).
pub fn hash_secret(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The part of a key shown in lists.
pub fn display_prefix(secret: &str) -> String {
    secret.chars().take(DISPLAY_PREFIX_LEN).collect()
}

/// The authenticated caller of a request (request extension).
#[derive(Debug, Clone, PartialEq)]
pub struct InboundIdentity {
    pub id: String,
    pub name: String,
    pub daily_budget_usd: Option<f64>,
    pub monthly_budget_usd: Option<f64>,
    pub allowed_models: Vec<String>,
}

impl From<&InboundKeyRecord> for InboundIdentity {
    fn from(r: &InboundKeyRecord) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            daily_budget_usd: r.daily_budget_usd,
            monthly_budget_usd: r.monthly_budget_usd,
            allowed_models: r.allowed_models.clone(),
        }
    }
}

/// `*`-glob match, case-insensitive.
fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    let text = text.to_ascii_lowercase();
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut rest = text.as_str();
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            match rest.strip_prefix(part) {
                Some(r) => rest = r,
                None => return false,
            }
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else if let Some(pos) = rest.find(part) {
            rest = &rest[pos + part.len()..];
        } else {
            return false;
        }
    }
    true
}

impl InboundIdentity {
    /// Whether this key may use `model` (an empty allowlist allows all).
    pub fn allows_model(&self, model: &str) -> bool {
        self.allowed_models.is_empty()
            || self
                .allowed_models
                .iter()
                .any(|pattern| glob_match(pattern.trim(), model))
    }
}

struct Snapshot {
    db: Arc<Database>,
    /// hash → record
    keys: HashMap<String, InboundKeyRecord>,
}

fn snapshot() -> &'static RwLock<Option<Snapshot>> {
    static SNAPSHOT: OnceLock<RwLock<Option<Snapshot>>> = OnceLock::new();
    SNAPSHOT.get_or_init(Default::default)
}

/// Loads the keys of `db` into the in-memory snapshot.
pub fn reload(db: &Arc<Database>) {
    let keys = match db.list_inbound_keys_with_hash() {
        Ok(keys) => keys,
        Err(e) => {
            log::warn!("[InboundKeys] failed to load keys: {e}");
            Vec::new()
        }
    };
    let keys = keys.into_iter().map(|(r, hash)| (hash, r)).collect();
    if let Ok(mut snap) = snapshot().write() {
        *snap = Some(Snapshot {
            db: db.clone(),
            keys,
        });
    }
}

/// Whether at least one enabled key exists.
pub fn has_enabled_keys() -> bool {
    snapshot()
        .read()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.keys.values().any(|k| k.enabled)))
        .unwrap_or(false)
}

/// Outcome of looking up a presented key.
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    Valid(InboundIdentity),
    Disabled,
    Unknown,
}

pub fn lookup(secret: &str) -> Lookup {
    let hash = hash_secret(secret);
    let Ok(snap) = snapshot().read() else {
        return Lookup::Unknown;
    };
    match snap.as_ref().and_then(|s| s.keys.get(&hash)) {
        Some(record) if record.enabled => Lookup::Valid(record.into()),
        Some(_) => Lookup::Disabled,
        None => Lookup::Unknown,
    }
}

/// The inbound key a request presents, if any: the dedicated header first,
/// then the usual credential headers and Gemini's `key` query parameter.
/// Only `ccsk-` values count — anything else is the client's own credential.
pub fn presented_key(headers: &http::HeaderMap, uri: &http::Uri) -> Option<String> {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .map(|v| {
                v.strip_prefix("Bearer ")
                    .or_else(|| v.strip_prefix("bearer "))
                    .unwrap_or(v)
                    .trim()
            })
            .filter(|v| v.starts_with(KEY_PREFIX))
            .map(str::to_string)
    };
    header(KEY_HEADER)
        .or_else(|| header("x-api-key"))
        .or_else(|| header("authorization"))
        .or_else(|| header("x-goog-api-key"))
        .or_else(|| {
            url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
                .find(|(k, v)| k == "key" && v.starts_with(KEY_PREFIX))
                .map(|(_, v)| v.into_owned())
        })
}

/// `uri` without a `key=ccsk-…` query parameter, so an inbound key never
/// reaches an upstream through a passed-through query string.
pub fn strip_key_from_query(uri: &http::Uri) -> Option<http::Uri> {
    let query = uri.query()?;
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    if !pairs
        .iter()
        .any(|(k, v)| k == "key" && v.starts_with(KEY_PREFIX))
    {
        return None;
    }
    let kept: Vec<&(String, String)> = pairs
        .iter()
        .filter(|(k, v)| !(k == "key" && v.starts_with(KEY_PREFIX)))
        .collect();
    let mut path_and_query = uri.path().to_string();
    if !kept.is_empty() {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in kept {
            ser.append_pair(k, v);
        }
        path_and_query.push('?');
        path_and_query.push_str(&ser.finish());
    }
    let mut parts = uri.clone().into_parts();
    parts.path_and_query = path_and_query.parse().ok();
    http::Uri::from_parts(parts).ok()
}

// ---------------------------------------------------------------------------
// Budgets
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Spend {
    day: (i32, u32, u32),
    day_usd: f64,
    month: (i32, u32),
    month_usd: f64,
}

fn spend_map() -> &'static Mutex<HashMap<String, Spend>> {
    static SPEND: OnceLock<Mutex<HashMap<String, Spend>>> = OnceLock::new();
    SPEND.get_or_init(Default::default)
}

fn local_starts() -> ((i32, u32, u32), i64, (i32, u32), i64) {
    let now = Local::now();
    let day = (now.year(), now.month(), now.day());
    let month = (now.year(), now.month());
    let ts = |y, m, d| {
        Local
            .with_ymd_and_hms(y, m, d, 0, 0, 0)
            .earliest()
            .map(|t| t.timestamp())
            .unwrap_or(0)
    };
    (day, ts(day.0, day.1, day.2), month, ts(month.0, month.1, 1))
}

/// A budget that is used up.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetExceeded {
    pub period: &'static str,
    pub limit_usd: f64,
}

/// Today's and this month's spend of `key_id`, seeded from the database on
/// first use (and at each new day / month).
async fn current_spend(key_id: &str) -> (f64, f64) {
    let (day, day_start, month, month_start) = local_starts();
    let cached = spend_map().lock().ok().and_then(|m| m.get(key_id).copied());
    if let Some(s) = cached.filter(|s| s.day == day && s.month == month) {
        return (s.day_usd, s.month_usd);
    }
    let db = snapshot()
        .read()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.db.clone()));
    let Some(db) = db else {
        return (0.0, 0.0);
    };
    let id = key_id.to_string();
    let (day_usd, month_usd) = tokio::task::spawn_blocking(move || {
        (
            db.inbound_key_spend_since(&id, day_start).unwrap_or(0.0),
            db.inbound_key_spend_since(&id, month_start).unwrap_or(0.0),
        )
    })
    .await
    .unwrap_or((0.0, 0.0));
    if let Ok(mut map) = spend_map().lock() {
        map.insert(
            key_id.to_string(),
            Spend {
                day,
                day_usd,
                month,
                month_usd,
            },
        );
    }
    (day_usd, month_usd)
}

/// Whether `identity` still has budget left.
pub async fn check_budget(identity: &InboundIdentity) -> Result<(), BudgetExceeded> {
    if identity.daily_budget_usd.is_none() && identity.monthly_budget_usd.is_none() {
        return Ok(());
    }
    let (day, month) = current_spend(&identity.id).await;
    if let Some(limit) = identity.daily_budget_usd.filter(|l| day >= *l) {
        return Err(BudgetExceeded {
            period: "daily",
            limit_usd: limit,
        });
    }
    if let Some(limit) = identity.monthly_budget_usd.filter(|l| month >= *l) {
        return Err(BudgetExceeded {
            period: "monthly",
            limit_usd: limit,
        });
    }
    Ok(())
}

/// Adds the cost of a finished request to the key's counters.
pub fn add_spend(key_id: &str, usd: f64) {
    if !(usd.is_finite() && usd > 0.0) {
        return;
    }
    let (day, _, month, _) = local_starts();
    if let Ok(mut map) = spend_map().lock() {
        // Not seeded yet: the next budget check reads the row from the DB.
        if let Some(s) = map.get_mut(key_id) {
            if s.day == day && s.month == month {
                s.day_usd += usd;
                s.month_usd += usd;
            } else {
                map.remove(key_id);
            }
        }
    }
}

/// Forgets cached spend (after a key changed or was deleted).
pub fn reset_spend(key_id: &str) {
    if let Ok(mut map) = spend_map().lock() {
        map.remove(key_id);
    }
}

// ---------------------------------------------------------------------------
// Management (IPC commands)
// ---------------------------------------------------------------------------

/// Editable fields of a key.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
#[serde(rename_all = "camelCase")]
pub struct InboundKeyInput {
    pub name: String,
    #[serde(default)]
    pub daily_budget_usd: Option<f64>,
    #[serde(default)]
    pub monthly_budget_usd: Option<f64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub allowed_models: Vec<String>,
    /// Only used by updates; new keys start enabled.
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// A key with its usage, as the settings page lists it.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InboundKeyView {
    pub key: InboundKeyRecord,
    pub usage: crate::database::InboundKeyUsage,
}

/// A newly created key; `secret` is shown once and never stored.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CreatedInboundKey {
    pub key: InboundKeyRecord,
    pub secret: String,
}

fn validate(input: &InboundKeyInput) -> Result<InboundKeyInput, crate::error::AppError> {
    use crate::error::AppError;
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(AppError::InvalidInput(
            "key name must be 1–64 characters".into(),
        ));
    }
    for budget in [input.daily_budget_usd, input.monthly_budget_usd]
        .into_iter()
        .flatten()
    {
        if !(budget.is_finite() && budget > 0.0) {
            return Err(AppError::InvalidInput(
                "budgets must be positive amounts".into(),
            ));
        }
    }
    let models: Vec<String> = input
        .allowed_models
        .iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    if models.len() > 100 || models.iter().any(|m| m.len() > 200) {
        return Err(AppError::InvalidInput(
            "too many or too long model patterns".into(),
        ));
    }
    Ok(InboundKeyInput {
        name: name.to_string(),
        allowed_models: models,
        ..input.clone()
    })
}

/// Every key with today's and this month's usage.
pub fn list_views(db: &Database) -> Result<Vec<InboundKeyView>, crate::error::AppError> {
    let (_, day_start, _, month_start) = local_starts();
    let usage = db.inbound_key_usage(day_start, month_start)?;
    Ok(db
        .list_inbound_keys()?
        .into_iter()
        .map(|key| InboundKeyView {
            usage: usage.get(&key.id).cloned().unwrap_or_default(),
            key,
        })
        .collect())
}

pub fn create(
    db: &Arc<Database>,
    input: &InboundKeyInput,
) -> Result<CreatedInboundKey, crate::error::AppError> {
    let input = validate(input)?;
    let secret = generate_secret();
    let key = InboundKeyRecord {
        id: uuid::Uuid::new_v4().to_string(),
        name: input.name,
        key_prefix: display_prefix(&secret),
        enabled: true,
        daily_budget_usd: input.daily_budget_usd,
        monthly_budget_usd: input.monthly_budget_usd,
        allowed_models: input.allowed_models,
        created_at: chrono::Utc::now().timestamp(),
    };
    db.insert_inbound_key(&key, &hash_secret(&secret))?;
    reload(db);
    Ok(CreatedInboundKey { key, secret })
}

pub fn update(
    db: &Arc<Database>,
    id: &str,
    input: &InboundKeyInput,
) -> Result<InboundKeyView, crate::error::AppError> {
    let input = validate(input)?;
    let mut key = db
        .get_inbound_key(id)?
        .ok_or_else(|| crate::error::AppError::InvalidInput(format!("no inbound key {id}")))?;
    key.name = input.name;
    key.daily_budget_usd = input.daily_budget_usd;
    key.monthly_budget_usd = input.monthly_budget_usd;
    key.allowed_models = input.allowed_models;
    if let Some(enabled) = input.enabled {
        key.enabled = enabled;
    }
    db.update_inbound_key(&key)?;
    reset_spend(id);
    reload(db);
    let usage = list_views(db)?
        .into_iter()
        .find(|v| v.key.id == id)
        .map(|v| v.usage)
        .unwrap_or_default();
    Ok(InboundKeyView { key, usage })
}

/// Deletes a key; its past usage rows keep the id for attribution.
pub fn delete(db: &Arc<Database>, id: &str) -> Result<bool, crate::error::AppError> {
    let deleted = db.delete_inbound_key(id)?;
    reset_spend(id);
    reload(db);
    Ok(deleted)
}

// ---------------------------------------------------------------------------
// Attribution on the usage write path
// ---------------------------------------------------------------------------

tokio::task_local! {
    static KEY_ID: Option<String>;
}

/// Runs `f` (a blocking usage write) with `key_id` as the request's key.
pub fn sync_scope<R>(key_id: Option<String>, f: impl FnOnce() -> R) -> R {
    KEY_ID.sync_scope(key_id, f)
}

/// The inbound key of the usage row being written, if any.
pub fn current_key_id() -> Option<String> {
    KEY_ID.try_with(|id| id.clone()).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_hash_and_prefix() {
        let a = generate_secret();
        let b = generate_secret();
        assert!(a.starts_with(KEY_PREFIX));
        assert_eq!(a.len(), KEY_PREFIX.len() + 48);
        assert_ne!(a, b);
        assert_eq!(hash_secret("x").len(), 64);
        assert_eq!(hash_secret(&a), hash_secret(&a));
        assert_eq!(display_prefix(&a).len(), 12);
    }

    #[test]
    fn glob_matching() {
        assert!(glob_match("model-*", "model-large"));
        assert!(glob_match("*-mini", "Fast-Mini"));
        assert!(glob_match("a*b*c", "axxbyyc"));
        assert!(glob_match("exact", "EXACT"));
        assert!(!glob_match("model-*", "other-model"));
        assert!(!glob_match("a*b*c", "axxbyy"));
        let identity = InboundIdentity {
            id: "k".into(),
            name: "k".into(),
            daily_budget_usd: None,
            monthly_budget_usd: None,
            allowed_models: vec![],
        };
        assert!(identity.allows_model("anything"));
        let limited = InboundIdentity {
            allowed_models: vec!["cheap-*".into()],
            ..identity
        };
        assert!(limited.allows_model("cheap-1"));
        assert!(!limited.allows_model("expensive-1"));
    }

    #[test]
    fn presented_key_sources() {
        let uri: http::Uri = "/v1/messages".parse().unwrap();
        let with = |name: &str, value: &str| {
            let mut h = http::HeaderMap::new();
            h.insert(
                http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                value.parse().unwrap(),
            );
            h
        };
        assert_eq!(
            presented_key(&with("x-api-key", "ccsk-1"), &uri).as_deref(),
            Some("ccsk-1")
        );
        assert_eq!(
            presented_key(&with("authorization", "Bearer ccsk-2"), &uri).as_deref(),
            Some("ccsk-2")
        );
        assert_eq!(
            presented_key(&with("x-cc-switch-key", "ccsk-3"), &uri).as_deref(),
            Some("ccsk-3")
        );
        // A client's own (upstream) credential is not an inbound key.
        assert_eq!(presented_key(&with("x-api-key", "sk-upstream"), &uri), None);
        let gemini: http::Uri = "/v1beta/models/m:generateContent?alt=sse&key=ccsk-4"
            .parse()
            .unwrap();
        assert_eq!(
            presented_key(&http::HeaderMap::new(), &gemini).as_deref(),
            Some("ccsk-4")
        );
        assert_eq!(
            strip_key_from_query(&gemini).unwrap().to_string(),
            "/v1beta/models/m:generateContent?alt=sse"
        );
        assert_eq!(strip_key_from_query(&uri), None);
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn lookup_budget_and_attribution() {
        let db = Arc::new(Database::memory().unwrap());
        let secret = generate_secret();
        let record = InboundKeyRecord {
            id: "k-budget".into(),
            name: "CI".into(),
            key_prefix: display_prefix(&secret),
            enabled: true,
            daily_budget_usd: Some(1.0),
            monthly_budget_usd: None,
            allowed_models: vec![],
            created_at: 0,
        };
        db.insert_inbound_key(&record, &hash_secret(&secret))
            .unwrap();
        reload(&db);
        assert!(has_enabled_keys());
        let Lookup::Valid(identity) = lookup(&secret) else {
            panic!("key not found");
        };
        assert_eq!(identity.name, "CI");
        assert_eq!(lookup("ccsk-wrong"), Lookup::Unknown);

        reset_spend("k-budget");
        assert_eq!(check_budget(&identity).await, Ok(()));
        add_spend("k-budget", 0.6);
        assert_eq!(check_budget(&identity).await, Ok(()));
        add_spend("k-budget", 0.6);
        assert_eq!(
            check_budget(&identity).await,
            Err(BudgetExceeded {
                period: "daily",
                limit_usd: 1.0
            })
        );

        // Counters are seeded from the database (they survive a restart).
        reset_spend("k-budget");
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    total_cost_usd, latency_ms, status_code, created_at, inbound_key_id)
                 VALUES ('r', 'p', 'claude', 'm', '2', 1, 200, ?1, 'k-budget')",
                [chrono::Utc::now().timestamp()],
            )
            .unwrap();
        }
        assert!(check_budget(&identity).await.is_err());

        let mut disabled = record.clone();
        disabled.enabled = false;
        db.update_inbound_key(&disabled).unwrap();
        reload(&db);
        assert_eq!(lookup(&secret), Lookup::Disabled);
        assert!(!has_enabled_keys());

        assert_eq!(current_key_id(), None);
        assert_eq!(
            sync_scope(Some("k".into()), current_key_id),
            Some("k".to_string())
        );
        reset_spend("k-budget");
    }
}

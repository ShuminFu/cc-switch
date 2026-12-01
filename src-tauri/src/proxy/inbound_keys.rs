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
//!
//! CCS-1308 adds per-key RPM / TPM / concurrency limits (enforced in the
//! shared `LimitRegistry` under `key:<id>`), an expiry date, app scoping, a
//! last-used time (written in batches) and rotation, where the previous
//! secret keeps working for a grace period.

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

/// Apps whose proxy routes a key can be scoped to.
pub const PROXY_APPS: [&str; 5] = ["claude", "claude-desktop", "codex", "gemini", "grokbuild"];

/// The app a proxy route belongs to (for app scoping), if any.
pub fn app_of_path(path: &str) -> Option<&'static str> {
    let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
    match first {
        "claude-desktop" => Some("claude-desktop"),
        "claude" => Some("claude"),
        "codex" => Some("codex"),
        "grokbuild" => Some("grokbuild"),
        "gemini" | "v1beta" => Some("gemini"),
        _ if path.contains("/messages") => Some("claude"),
        "v1" | "chat" | "responses" | "models" => Some("codex"),
        _ => None,
    }
}

/// The authenticated caller of a request (request extension).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InboundIdentity {
    pub id: String,
    pub name: String,
    pub daily_budget_usd: Option<f64>,
    pub monthly_budget_usd: Option<f64>,
    pub allowed_models: Vec<String>,
    /// Apps this key may call; empty = all (CCS-1308).
    pub allowed_apps: Vec<String>,
    pub rpm: Option<u32>,
    pub tpm: Option<u64>,
    pub max_concurrency: Option<u32>,
}

impl From<&InboundKeyRecord> for InboundIdentity {
    fn from(r: &InboundKeyRecord) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            daily_budget_usd: r.daily_budget_usd,
            monthly_budget_usd: r.monthly_budget_usd,
            allowed_models: r.allowed_models.clone(),
            allowed_apps: r.allowed_apps.clone(),
            rpm: r.rpm,
            tpm: r.tpm,
            max_concurrency: r.max_concurrency,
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

    /// Whether this key may call `app`'s routes (an empty list allows all).
    pub fn allows_app(&self, app: &str) -> bool {
        self.allowed_apps.is_empty() || self.allowed_apps.iter().any(|a| a == app)
    }

    /// The key's own limits, if it has any (CCS-1308). They never queue:
    /// a request over a limit is answered with 429 at once.
    pub fn limits(&self) -> Option<crate::proxy::routing::limits::ProviderLimits> {
        let limits = crate::proxy::routing::limits::ProviderLimits {
            max_concurrency: self.max_concurrency,
            rpm: self.rpm,
            tpm: self.tpm,
            when_exhausted: crate::proxy::routing::limits::LimitAction::Failover,
            max_wait_ms: 0,
        };
        (!limits.is_empty()).then_some(limits)
    }

    /// The first of `models` this key may not use (CCS-917).
    pub fn disallowed_model<'a>(
        &self,
        models: impl IntoIterator<Item = &'a str>,
    ) -> Option<&'a str> {
        models.into_iter().find(|m| !self.allows_model(m))
    }
}

struct Snapshot {
    db: Arc<Database>,
    /// hash → record
    keys: HashMap<String, InboundKeyRecord>,
    /// previous hash of a rotated key → (key id, valid until)
    previous: HashMap<String, (String, i64)>,
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

fn is_expired(record: &InboundKeyRecord, now: i64) -> bool {
    record.expires_at.is_some_and(|at| at <= now)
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
    let mut map = HashMap::new();
    let mut previous = HashMap::new();
    for stored in keys {
        if let (Some(hash), Some(until)) =
            (stored.previous_hash, stored.record.previous_valid_until)
        {
            previous.insert(hash, (stored.record.id.clone(), until));
        }
        map.insert(stored.hash, stored.record);
    }
    if let Ok(mut snap) = snapshot().write() {
        *snap = Some(Snapshot {
            db: db.clone(),
            keys: map,
            previous,
        });
    }
}

/// Whether at least one enabled, unexpired key exists.
pub fn has_enabled_keys() -> bool {
    let now = now_secs();
    snapshot()
        .read()
        .ok()
        .and_then(|s| {
            s.as_ref()
                .map(|s| s.keys.values().any(|k| k.enabled && !is_expired(k, now)))
        })
        .unwrap_or(false)
}

/// Outcome of looking up a presented key.
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    Valid(InboundIdentity),
    Disabled,
    /// Past its expiry date (CCS-1308).
    Expired,
    Unknown,
}

pub fn lookup(secret: &str) -> Lookup {
    lookup_at(secret, now_secs())
}

fn lookup_at(secret: &str, now: i64) -> Lookup {
    let hash = hash_secret(secret);
    let outcome = {
        let Ok(snap) = snapshot().read() else {
            return Lookup::Unknown;
        };
        let Some(snap) = snap.as_ref() else {
            return Lookup::Unknown;
        };
        // A rotated key's previous secret works until its grace period ends.
        let record = snap.keys.get(&hash).or_else(|| {
            let (id, until) = snap.previous.get(&hash)?;
            if *until <= now {
                return None;
            }
            snap.keys.values().find(|r| &r.id == id)
        });
        match record {
            Some(record) if !record.enabled => Lookup::Disabled,
            Some(record) if is_expired(record, now) => Lookup::Expired,
            Some(record) => Lookup::Valid(record.into()),
            None => Lookup::Unknown,
        }
    };
    // Outside the snapshot lock: `touch` reads the snapshot itself.
    if let Lookup::Valid(identity) = &outcome {
        touch(&identity.id, now);
    }
    outcome
}

// ---------------------------------------------------------------------------
// Last use (CCS-1308): kept in memory, written in batches
// ---------------------------------------------------------------------------

/// Shortest time between two batched writes of last-use times.
const LAST_USED_FLUSH_SECS: i64 = 60;

#[derive(Default)]
struct LastUsed {
    pending: HashMap<String, i64>,
    flushed_at: i64,
}

fn last_used() -> &'static Mutex<LastUsed> {
    static LAST_USED: OnceLock<Mutex<LastUsed>> = OnceLock::new();
    LAST_USED.get_or_init(Default::default)
}

/// Notes that key `id` was used at `now`; writes the batch once a minute.
fn touch(id: &str, now: i64) {
    let batch = {
        let Ok(mut state) = last_used().lock() else {
            return;
        };
        state.pending.insert(id.to_string(), now);
        if now - state.flushed_at < LAST_USED_FLUSH_SECS {
            return;
        }
        state.flushed_at = now;
        std::mem::take(&mut state.pending)
    };
    let db = snapshot()
        .read()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.db.clone()));
    let Some(db) = db else {
        return;
    };
    let batch: Vec<(String, i64)> = batch.into_iter().collect();
    let write = move || {
        if let Err(e) = db.touch_inbound_keys(&batch) {
            log::debug!("[InboundKeys] failed to store last-use times: {e}");
        }
    };
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => drop(handle.spawn_blocking(write)),
        Err(_) => write(),
    }
}

/// Writes pending last-use times now (before the keys are listed).
fn flush_last_used(db: &Database) {
    let batch: Vec<(String, i64)> = match last_used().lock() {
        Ok(mut state) => std::mem::take(&mut state.pending).into_iter().collect(),
        Err(_) => return,
    };
    if let Err(e) = db.touch_inbound_keys(&batch) {
        log::debug!("[InboundKeys] failed to store last-use times: {e}");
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
    /// Last writer batch the seed read (CCS-1007).
    batch: u64,
}

/// A key's counters: being seeded from the database (spend reported
/// meanwhile is kept with its writer batch), or seeded.
#[derive(Debug)]
enum KeySpend {
    Seeding(Vec<(Option<u64>, f64)>),
    Seeded(Spend),
}

/// Spend counters and in-flight reservations of every key, under one lock
/// (CCS-1007: seeding, `add_spend` and admission never race).
#[derive(Debug, Default)]
struct Ledger {
    spend: HashMap<String, KeySpend>,
    reserved: HashMap<String, f64>,
}

fn ledger() -> std::sync::MutexGuard<'static, Ledger> {
    static LEDGER: OnceLock<Mutex<Ledger>> = OnceLock::new();
    LEDGER
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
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
    /// Seconds until the period resets (CCS-1011).
    pub retry_after_secs: u64,
}

impl BudgetExceeded {
    fn new(period: crate::proxy::routing::budget::BudgetPeriod, limit_usd: f64) -> Self {
        Self {
            period: period.as_str(),
            limit_usd,
            retry_after_secs: crate::proxy::routing::budget::secs_until_reset(period, Local::now()),
        }
    }
}

/// The seeded counters of `key_id` for the current day and month.
fn seeded(ledger: &Ledger, key_id: &str) -> Option<Spend> {
    let (day, _, month, _) = local_starts();
    match ledger.spend.get(key_id) {
        Some(KeySpend::Seeded(s)) if s.day == day && s.month == month => Some(*s),
        _ => None,
    }
}

/// Seeds `key_id`'s counters from the database unless they are current.
/// The database read and the writer's spend callbacks are ordered by writer
/// batch: callbacks of batches the read already includes are skipped, later
/// ones (also those arriving while the read runs) are added.
async fn ensure_seeded(key_id: &str) {
    let (day, day_start, month, month_start) = local_starts();
    {
        let mut ledger = ledger();
        if seeded(&ledger, key_id).is_some() {
            return;
        }
        if !matches!(ledger.spend.get(key_id), Some(KeySpend::Seeding(_))) {
            ledger
                .spend
                .insert(key_id.to_string(), KeySpend::Seeding(Vec::new()));
        }
    }
    let db = snapshot()
        .read()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.db.clone()));
    let read = match db {
        Some(db) => {
            let id = key_id.to_string();
            tokio::task::spawn_blocking(move || {
                db.inbound_key_spend_seed(&id, day_start, month_start)
                    .unwrap_or((0.0, 0.0, 0))
            })
            .await
            .unwrap_or((0.0, 0.0, 0))
        }
        None => (0.0, 0.0, 0),
    };
    let (mut day_usd, mut month_usd, batch) = read;
    let mut ledger = ledger();
    if seeded(&ledger, key_id).is_some() {
        // A concurrent seed finished first.
        return;
    }
    if let Some(KeySpend::Seeding(pending)) = ledger.spend.remove(key_id) {
        for (row_batch, usd) in pending {
            if row_batch.is_none_or(|b| b > batch) {
                day_usd += usd;
                month_usd += usd;
            }
        }
    }
    ledger.spend.insert(
        key_id.to_string(),
        KeySpend::Seeded(Spend {
            day,
            day_usd,
            month,
            month_usd,
            batch,
        }),
    );
}

/// The budget of `identity` that is used up counting `reserved_extra` on
/// top of spend and reservations, if any.
fn exceeded(identity: &InboundIdentity, spend: Spend, reserved: f64) -> Option<BudgetExceeded> {
    use crate::proxy::routing::budget::BudgetPeriod;
    use crate::proxy::routing::budget::BUDGET_EPSILON_USD;
    if let Some(limit) = identity
        .daily_budget_usd
        .filter(|l| spend.day_usd + reserved >= *l - BUDGET_EPSILON_USD)
    {
        return Some(BudgetExceeded::new(BudgetPeriod::Daily, limit));
    }
    identity
        .monthly_budget_usd
        .filter(|l| spend.month_usd + reserved >= *l - BUDGET_EPSILON_USD)
        .map(|limit| BudgetExceeded::new(BudgetPeriod::Monthly, limit))
}

/// Whether `identity` still has budget left, counting in-flight
/// reservations.
pub async fn check_budget(identity: &InboundIdentity) -> Result<(), BudgetExceeded> {
    if identity.daily_budget_usd.is_none() && identity.monthly_budget_usd.is_none() {
        return Ok(());
    }
    ensure_seeded(&identity.id).await;
    let ledger = ledger();
    let Some(spend) = seeded(&ledger, &identity.id) else {
        return Ok(());
    };
    let reserved = ledger.reserved.get(&identity.id).copied().unwrap_or(0.0);
    exceeded(identity, spend, reserved).map_or(Ok(()), Err)
}

/// Admits a request of `identity` estimated at `estimate_usd` (CCS-1007):
/// checks the budget and reserves the estimate under one lock. The
/// reservation is released when dropped (usage added, error or abort).
pub async fn reserve(
    identity: &InboundIdentity,
    estimate_usd: f64,
) -> Result<Option<crate::proxy::routing::budget::Reservation>, BudgetExceeded> {
    if identity.daily_budget_usd.is_none() && identity.monthly_budget_usd.is_none() {
        return Ok(None);
    }
    ensure_seeded(&identity.id).await;
    let estimate = if estimate_usd.is_finite() {
        estimate_usd.max(0.0)
    } else {
        0.0
    };
    let mut book = ledger();
    let Some(spend) = seeded(&book, &identity.id) else {
        return Ok(None);
    };
    let reserved = book.reserved.entry(identity.id.clone()).or_default();
    if let Some(exceeded) = exceeded(identity, spend, *reserved) {
        return Err(exceeded);
    }
    *reserved += estimate;
    let id = identity.id.clone();
    Ok(Some(crate::proxy::routing::budget::Reservation::new(
        move || {
            let mut ledger = ledger();
            if let Some(reserved) = ledger.reserved.get_mut(&id) {
                *reserved -= estimate;
                if *reserved < crate::proxy::routing::budget::BUDGET_EPSILON_USD {
                    ledger.reserved.remove(&id);
                }
            }
        },
    )))
}

/// Adds the cost of a finished request to the key's counters (called by the
/// usage writer after the row's batch committed).
pub fn add_spend(key_id: &str, usd: f64) {
    if !(usd.is_finite() && usd > 0.0) {
        return;
    }
    if let Ok(mut series) = key_series().lock() {
        series.entry(key_id.to_string()).or_default().cost_usd += usd;
    }
    let batch = crate::proxy::usage::writer::current_batch();
    let (day, _, month, _) = local_starts();
    let mut ledger = ledger();
    match ledger.spend.get_mut(key_id) {
        Some(KeySpend::Seeding(pending)) => pending.push((batch, usd)),
        Some(KeySpend::Seeded(s)) if s.day == day && s.month == month => {
            // A batch the seed already read is in the counters.
            let added = if batch.is_none_or(|b| b > s.batch) {
                usd
            } else {
                0.0
            };
            s.day_usd += added;
            s.month_usd += added;
        }
        Some(KeySpend::Seeded(_)) => {
            // A new day or month: the next check seeds again.
            ledger.spend.remove(key_id);
        }
        // Not seeded yet: the next budget check reads the row from the DB.
        None => {}
    }
}

/// Forgets cached spend (after a key changed or was deleted).
pub fn reset_spend(key_id: &str) {
    ledger().spend.remove(key_id);
}

// ---------------------------------------------------------------------------
// Per-key Prometheus series (CCS-1309)
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy)]
struct KeySeries {
    requests: u64,
    cost_usd: f64,
}

fn key_series() -> &'static Mutex<HashMap<String, KeySeries>> {
    static SERIES: OnceLock<Mutex<HashMap<String, KeySeries>>> = OnceLock::new();
    SERIES.get_or_init(Default::default)
}

/// Counts an authenticated request of `key_id`.
pub fn count_request(key_id: &str) {
    if let Ok(mut series) = key_series().lock() {
        series.entry(key_id.to_string()).or_default().requests += 1;
    }
}

fn escape_label(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Request and cost counters per inbound key, labelled with the key name.
/// Only keys that still exist are exported, so the series stay bounded by
/// the number of keys.
pub fn render_prometheus() -> String {
    let names: HashMap<String, String> = snapshot()
        .read()
        .ok()
        .and_then(|s| {
            s.as_ref().map(|s| {
                s.keys
                    .values()
                    .map(|k| (k.id.clone(), k.name.clone()))
                    .collect()
            })
        })
        .unwrap_or_default();
    let series: Vec<(String, KeySeries)> = match key_series().lock() {
        Ok(map) => {
            let mut v: Vec<_> = map
                .iter()
                .filter(|(id, _)| names.contains_key(*id))
                .map(|(id, s)| (id.clone(), *s))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        }
        Err(_) => return String::new(),
    };
    if series.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("# HELP ccswitch_inbound_key_requests_total Requests authenticated with an inbound API key.\n");
    out.push_str("# TYPE ccswitch_inbound_key_requests_total counter\n");
    for (id, s) in &series {
        out.push_str(&format!(
            "ccswitch_inbound_key_requests_total{{key=\"{}\",key_id=\"{}\"}} {}\n",
            escape_label(&names[id]),
            escape_label(id),
            s.requests
        ));
    }
    out.push_str("# HELP ccswitch_inbound_key_cost_usd_total Cost (USD) of requests made with an inbound API key.\n");
    out.push_str("# TYPE ccswitch_inbound_key_cost_usd_total counter\n");
    for (id, s) in &series {
        out.push_str(&format!(
            "ccswitch_inbound_key_cost_usd_total{{key=\"{}\",key_id=\"{}\"}} {}\n",
            escape_label(&names[id]),
            escape_label(id),
            s.cost_usd
        ));
    }
    out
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
    /// Requests per minute (CCS-1308).
    #[serde(default)]
    pub rpm: Option<u32>,
    /// Tokens per minute, charged with the request size.
    #[serde(default)]
    pub tpm: Option<u64>,
    /// Requests in flight at once.
    #[serde(default)]
    pub max_concurrency: Option<u32>,
    /// Unix seconds after which the key is refused.
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// Apps the key may call; empty = all.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub allowed_apps: Vec<String>,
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
    if input.rpm == Some(0) || input.tpm == Some(0) || input.max_concurrency == Some(0) {
        return Err(AppError::InvalidInput(
            "rate limits must be positive numbers".into(),
        ));
    }
    if input.expires_at.is_some_and(|at| at <= 0) {
        return Err(AppError::InvalidInput("invalid expiry date".into()));
    }
    let mut apps: Vec<String> = Vec::new();
    for app in &input.allowed_apps {
        let app = app.trim();
        if !PROXY_APPS.contains(&app) {
            return Err(AppError::InvalidInput(format!("unknown app {app}")));
        }
        if !apps.iter().any(|a| a == app) {
            apps.push(app.to_string());
        }
    }
    Ok(InboundKeyInput {
        name: name.to_string(),
        allowed_models: models,
        allowed_apps: apps,
        ..input.clone()
    })
}

/// Every key with today's and this month's usage.
pub fn list_views(db: &Database) -> Result<Vec<InboundKeyView>, crate::error::AppError> {
    flush_last_used(db);
    let (_, day_start, _, month_start) = local_starts();
    let usage = db.inbound_key_usage(day_start, month_start)?;
    Ok(db
        .list_inbound_keys()?
        .into_iter()
        .map(|key| {
            let mut usage = usage.get(&key.id).cloned().unwrap_or_default();
            // Requests that were not logged still count as a use.
            usage.last_used_at = usage.last_used_at.max(key.last_used_at);
            InboundKeyView { usage, key }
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
        rpm: input.rpm,
        tpm: input.tpm,
        max_concurrency: input.max_concurrency,
        expires_at: input.expires_at,
        allowed_apps: input.allowed_apps,
        last_used_at: None,
        previous_valid_until: None,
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
    key.rpm = input.rpm;
    key.tpm = input.tpm;
    key.max_concurrency = input.max_concurrency;
    key.expires_at = input.expires_at;
    key.allowed_apps = input.allowed_apps;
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

/// Longest grace period of a rotated key's previous secret.
pub const MAX_ROTATION_GRACE_MINUTES: u32 = 7 * 24 * 60;

/// Gives a key a new secret (CCS-1308). The previous secret keeps working for
/// `grace_minutes` (0 = revoked at once). The new secret is shown once.
pub fn rotate(
    db: &Arc<Database>,
    id: &str,
    grace_minutes: u32,
) -> Result<CreatedInboundKey, crate::error::AppError> {
    use crate::error::AppError;
    if grace_minutes > MAX_ROTATION_GRACE_MINUTES {
        return Err(AppError::InvalidInput(
            "grace period is at most 7 days".into(),
        ));
    }
    let secret = generate_secret();
    let until = (grace_minutes > 0).then(|| now_secs() + i64::from(grace_minutes) * 60);
    if !db.rotate_inbound_key(id, &hash_secret(&secret), &display_prefix(&secret), until)? {
        return Err(AppError::InvalidInput(format!("no inbound key {id}")));
    }
    reload(db);
    let key = db
        .get_inbound_key(id)?
        .ok_or_else(|| AppError::InvalidInput(format!("no inbound key {id}")))?;
    Ok(CreatedInboundKey { key, secret })
}

/// Deletes a key; its past usage rows keep the id for attribution.
pub fn delete(db: &Arc<Database>, id: &str) -> Result<bool, crate::error::AppError> {
    let deleted = db.delete_inbound_key(id)?;
    reset_spend(id);
    if let Ok(mut series) = key_series().lock() {
        series.remove(id);
    }
    reload(db);
    Ok(deleted)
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
            ..Default::default()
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
            created_at: 0,
            ..Default::default()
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
        let exceeded = check_budget(&identity).await.unwrap_err();
        assert_eq!((exceeded.period, exceeded.limit_usd), ("daily", 1.0));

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

        reset_spend("k-budget");
    }

    /// CCS-1007 AC: 20 concurrent requests against a $1 key with a $0.10
    /// estimate each: at most 10 are admitted; an aborted request releases
    /// its reservation. CCS-1011: the refusal carries the time to midnight.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[serial_test::serial]
    async fn concurrent_requests_cannot_overshoot_a_key_budget() {
        let db = Arc::new(Database::memory().unwrap());
        let secret = generate_secret();
        let record = InboundKeyRecord {
            id: "k-reserve".into(),
            name: "Reserve".into(),
            key_prefix: display_prefix(&secret),
            enabled: true,
            daily_budget_usd: Some(1.0),
            monthly_budget_usd: None,
            allowed_models: vec![],
            created_at: 0,
            ..Default::default()
        };
        db.insert_inbound_key(&record, &hash_secret(&secret))
            .unwrap();
        reload(&db);
        reset_spend("k-reserve");
        let identity = InboundIdentity::from(&record);
        let tasks: Vec<_> = (0..20)
            .map(|_| {
                let identity = identity.clone();
                tokio::spawn(async move { reserve(&identity, 0.10).await })
            })
            .collect();
        let mut admitted = Vec::new();
        let mut refused = Vec::new();
        for task in tasks {
            match task.await.unwrap() {
                Ok(reservation) => admitted.push(reservation.expect("budgeted key")),
                Err(exceeded) => refused.push(exceeded),
            }
        }
        assert_eq!(admitted.len(), 10);
        let until_midnight = crate::proxy::routing::budget::secs_until_reset(
            crate::proxy::routing::budget::BudgetPeriod::Daily,
            Local::now(),
        );
        assert!(refused
            .iter()
            .all(|e| e.period == "daily" && e.retry_after_secs.abs_diff(until_midnight) <= 2));
        assert!(check_budget(&identity).await.is_err());

        // The client went away: its reservation is released.
        admitted.pop();
        assert!(check_budget(&identity).await.is_ok());
        // A finished request's actual cost replaces its estimate.
        add_spend("k-reserve", 0.05);
        admitted.pop();
        assert!(reserve(&identity, 0.10).await.is_ok());
        drop(admitted);
        reset_spend("k-reserve");
    }

    #[test]
    fn app_scoping_by_route() {
        assert_eq!(app_of_path("/v1/messages"), Some("claude"));
        assert_eq!(app_of_path("/claude/v1/messages"), Some("claude"));
        assert_eq!(
            app_of_path("/claude-desktop/v1/messages"),
            Some("claude-desktop")
        );
        assert_eq!(app_of_path("/v1/chat/completions"), Some("codex"));
        assert_eq!(app_of_path("/responses"), Some("codex"));
        assert_eq!(app_of_path("/grokbuild/v1/responses"), Some("grokbuild"));
        assert_eq!(
            app_of_path("/v1beta/models/x:generateContent"),
            Some("gemini")
        );
        assert_eq!(app_of_path("/health"), None);
        let scoped = InboundIdentity {
            allowed_apps: vec!["codex".into()],
            ..Default::default()
        };
        assert!(scoped.allows_app("codex"));
        assert!(!scoped.allows_app("claude"));
        assert!(InboundIdentity::default().allows_app("claude"));
        assert!(InboundIdentity::default().limits().is_none());
    }

    /// CCS-1308: an expired key is refused; a rotated key's old secret works
    /// during the grace period only; use is recorded in batches.
    #[tokio::test]
    #[serial_test::serial]
    async fn expiry_rotation_and_last_use() {
        let db = Arc::new(Database::memory().unwrap());
        let created = create(
            &db,
            &InboundKeyInput {
                name: "rotating".into(),
                expires_at: Some(now_secs() + 3600),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(matches!(lookup(&created.secret), Lookup::Valid(_)));
        assert_eq!(
            lookup_at(&created.secret, now_secs() + 7200),
            Lookup::Expired
        );

        let rotated = rotate(&db, &created.key.id, 10).unwrap();
        assert_ne!(rotated.secret, created.secret);
        assert!(matches!(lookup(&rotated.secret), Lookup::Valid(_)));
        assert!(matches!(lookup(&created.secret), Lookup::Valid(_)));
        assert_eq!(
            lookup_at(&created.secret, now_secs() + 11 * 60),
            Lookup::Unknown,
            "the old secret ends with the grace period"
        );
        let again = rotate(&db, &created.key.id, 0).unwrap();
        assert_eq!(lookup(&rotated.secret), Lookup::Unknown);
        assert!(matches!(lookup(&again.secret), Lookup::Valid(_)));
        assert!(rotate(&db, &created.key.id, MAX_ROTATION_GRACE_MINUTES + 1).is_err());

        // The last use reaches the list (and the database) when listed.
        let views = list_views(&db).unwrap();
        assert!(views[0].usage.last_used_at.is_some());
        assert!(db
            .get_inbound_key(&created.key.id)
            .unwrap()
            .unwrap()
            .last_used_at
            .is_some());

        // Validation of the new fields.
        for bad in [
            InboundKeyInput {
                name: "x".into(),
                rpm: Some(0),
                ..Default::default()
            },
            InboundKeyInput {
                name: "x".into(),
                allowed_apps: vec!["nope".into()],
                ..Default::default()
            },
        ] {
            assert!(create(&db, &bad).is_err());
        }
        delete(&db, &created.key.id).unwrap();
    }
}

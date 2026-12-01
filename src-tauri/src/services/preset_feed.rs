//! Signed remote preset feed (FEAT-05).
//!
//! Lets a sponsor / URL / model change ship without an app release. The feed is
//! a JSON envelope
//!
//! ```json
//! { "version": 7, "min_app_version": "3.17.0", "payload": "<JSON string>", "signature": "<base64>" }
//! ```
//!
//! signed with ed25519 over
//! `"cc-switch-preset-feed/v1\n" + version + "\n" + min_app_version + "\n" + payload`.
//! The payload is the REF-18 registry format plus pricing rows and balance
//! adapters (see [`FeedPayload`]). Maintainers build and sign it with
//! `scripts/sign-preset-feed.mjs`.
//!
//! Trust and fallback rules:
//! - the public key is [`PRESET_FEED_PUBLIC_KEY`], separate from the updater key;
//! - a bad signature, an unknown `schema`, a `min_app_version` newer than this
//!   build, an unknown payload field or invalid rows reject the **whole** feed;
//!   the app then keeps the last verified feed, or the bundled data if there is
//!   none (offline start never depends on the network);
//! - the cache file is re-verified on every load, so editing it on disk does not
//!   bypass the signature;
//! - a feed older than the cached one is ignored (no rollback);
//! - the feed can only add / modify presets (applied in the frontend on top of
//!   the bundled arrays), pricing rows (INSERT OR IGNORE + repairs that only
//!   touch rows still holding the old value), balance adapters and coding-plan
//!   quota adapters (`codingPlanAdapters`, FEAT-15). It has no
//!   way to address user providers: the payload schema has no such field and
//!   unknown fields are rejected.

use crate::database::{Database, PricingSeed};
use crate::error::AppError;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// Maintainer ed25519 public key (raw 32 bytes, base64) for the preset feed.
///
/// PLACEHOLDER: this key was generated for development and its private half
/// was discarded, so no feed verifies until a maintainer replaces it with the
/// public key printed by `node scripts/sign-preset-feed.mjs keygen --out <file>`.
/// Until then every fetched feed is rejected and the bundled presets are used,
/// which is the safe default. Never commit the private key.
pub const PRESET_FEED_PUBLIC_KEY: &str = "vqjxJm5ySsu46J6X1Gsh52F1w8uJWaGs32hVIQjt6zY=";

/// Default feed location (overridable in settings).
pub const DEFAULT_PRESET_FEED_URL: &str =
    "https://raw.githubusercontent.com/farion1231/cc-switch/main/preset-feed/feed.json";

/// Payload schema this build understands.
pub const FEED_SCHEMA: u32 = 1;

const SIGNING_DOMAIN: &str = "cc-switch-preset-feed/v1";
const CACHE_FILE: &str = "preset-feed.json";
const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
/// Fetch at most once a day automatically.
const REFRESH_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
/// How often the background task checks whether a refresh is due.
const TICK: Duration = Duration::from_secs(60 * 60);

/// Apps whose presets the feed may add to or modify.
const PRESET_APPS: &[&str] = &[
    "claude",
    "claudeDesktop",
    "codex",
    "gemini",
    "opencode",
    "openclaw",
    "hermes",
];

/// Registry entry fields a feed vendor may set (mirrors `VENDOR_ENTRY_KEYS` in
/// `src/config/vendors/registry.ts`; a frontend test compares the two lists).
const VENDOR_KEYS: &[&str] = &[
    "websiteUrl",
    "apiKeyUrl",
    "icon",
    "iconColor",
    "isPartner",
    "primePartner",
    "partnerPromotionKey",
    "category",
    "nameKey",
    "providerId",
    "endpoints",
    "models",
    "defaults",
    "overrides",
    "apps",
];

/// Wire protocols of a vendor's `endpoints` (mirrors `VENDOR_PROTOCOLS`).
const VENDOR_PROTOCOLS: &[&str] = &["anthropic", "openaiChat", "openaiResponses", "gemini"];

fn is_https_url(value: &Value) -> bool {
    value.as_str().is_some_and(|s| s.starts_with("https://"))
}

/// Shape check of one feed vendor entry (the REF-18 registry entry schema).
/// The feed is signed, so this guards against malformed data, not attackers:
/// everything the frontend projects from must have the type it expects.
fn validate_vendor(name: &str, meta: &serde_json::Map<String, Value>) -> Result<(), String> {
    let is_app_map = |value: &Value| {
        value.as_object().is_some_and(|m| {
            m.iter()
                .all(|(app, v)| PRESET_APPS.contains(&app.as_str()) && v.is_object())
        })
    };
    for (key, value) in meta {
        if !VENDOR_KEYS.contains(&key.as_str()) {
            return Err(format!("vendor {name}: unknown field {key}"));
        }
        let ok = match key.as_str() {
            "isPartner" | "primePartner" => value.is_boolean(),
            "endpoints" => value.as_object().is_some_and(|m| {
                m.iter().all(|(protocol, spec)| {
                    VENDOR_PROTOCOLS.contains(&protocol.as_str())
                        && spec.as_object().is_some_and(|s| {
                            s.get("baseUrl").is_some_and(is_https_url)
                                && s.iter().all(|(k, v)| match k.as_str() {
                                    "baseUrl" => true,
                                    "endpointCandidates" => {
                                        v.as_array().is_some_and(|a| a.iter().all(is_https_url))
                                    }
                                    _ => false,
                                })
                        })
                })
            }),
            "models" => value.as_array().is_some_and(|models| {
                models.iter().all(|m| {
                    m.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.trim().is_empty())
                })
            }),
            "defaults" | "overrides" => is_app_map(value),
            "apps" => value.as_array().is_some_and(|apps| {
                apps.iter()
                    .all(|a| a.as_str().is_some_and(|a| PRESET_APPS.contains(&a)))
            }),
            _ => value.is_string(),
        };
        if !ok {
            return Err(format!("vendor {name}: bad {key}"));
        }
    }
    Ok(())
}

/// The signed envelope, exactly as served.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedEnvelope {
    pub version: u32,
    pub min_app_version: String,
    pub payload: String,
    pub signature: String,
}

/// Payload schema v1. Unknown fields reject the feed.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FeedPayload {
    schema: u32,
    /// Vendor registry overrides / additions (REF-18 `registry.json` shape).
    #[serde(default)]
    vendors: BTreeMap<String, serde_json::Map<String, Value>>,
    /// Per-app presets to add, or to modify by `name`.
    #[serde(default)]
    presets: BTreeMap<String, Vec<serde_json::Map<String, Value>>>,
    #[serde(default)]
    pricing: Option<PricingSeed>,
    #[serde(default)]
    balance_adapters: Vec<Value>,
    /// Coding-plan quota adapters (FEAT-15, `quota_adapters` schema).
    #[serde(default)]
    coding_plan_adapters: Vec<Value>,
}

/// A feed whose signature, schema and contents have been checked.
#[derive(Debug, Clone)]
pub struct VerifiedFeed {
    pub version: u32,
    /// Payload as JSON, handed to the frontend.
    pub payload: Value,
    pricing: Option<PricingSeed>,
    balance_adapters: Vec<crate::services::balance::BalanceAdapter>,
    coding_plan_adapters: Vec<crate::services::quota_adapters::CodingPlanAdapter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    Malformed(String),
    BadSignature,
    IncompatibleSchema(u32),
    AppTooOld(String),
    Invalid(String),
    Stale { cached: u32, fetched: u32 },
}

impl std::fmt::Display for FeedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(e) => write!(f, "malformed feed: {e}"),
            Self::BadSignature => write!(f, "invalid feed signature"),
            Self::IncompatibleSchema(s) => write!(f, "unsupported feed schema {s}"),
            Self::AppTooOld(v) => write!(f, "feed requires app version {v} or newer"),
            Self::Invalid(e) => write!(f, "invalid feed content: {e}"),
            Self::Stale { cached, fetched } => {
                write!(f, "feed version {fetched} is older than cached {cached}")
            }
        }
    }
}

fn signed_message(env: &FeedEnvelope) -> Vec<u8> {
    format!(
        "{SIGNING_DOMAIN}\n{}\n{}\n{}",
        env.version, env.min_app_version, env.payload
    )
    .into_bytes()
}

fn parse_version(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.trim().trim_start_matches('v')).ok()
}

/// Verify the signature first, then compatibility, then content.
pub fn verify_envelope(
    env: &FeedEnvelope,
    public_key: &[u8],
    app_version: &str,
) -> Result<VerifiedFeed, FeedError> {
    let signature = base64::engine::general_purpose::STANDARD
        .decode(env.signature.trim())
        .map_err(|_| FeedError::BadSignature)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
        .verify(&signed_message(env), &signature)
        .map_err(|_| FeedError::BadSignature)?;

    let min = parse_version(&env.min_app_version)
        .ok_or_else(|| FeedError::Malformed("min_app_version is not semver".into()))?;
    let app = parse_version(app_version)
        .ok_or_else(|| FeedError::Malformed(format!("app version {app_version}")))?;
    // Compare release numbers only: a 3.18.0-beta build accepts a 3.18.0 feed.
    if (app.major, app.minor, app.patch) < (min.major, min.minor, min.patch) {
        return Err(FeedError::AppTooOld(env.min_app_version.clone()));
    }

    // Check the schema before the strict parse so a future schema reports as
    // incompatible rather than as unknown fields.
    let raw: Value = serde_json::from_str(&env.payload)
        .map_err(|e| FeedError::Malformed(format!("payload: {e}")))?;
    let schema = raw.get("schema").and_then(Value::as_u64).unwrap_or(0) as u32;
    if schema != FEED_SCHEMA {
        return Err(FeedError::IncompatibleSchema(schema));
    }
    let payload: FeedPayload =
        serde_json::from_value(raw.clone()).map_err(|e| FeedError::Invalid(e.to_string()))?;
    validate_payload(&payload)?;
    let balance_adapters = crate::services::balance::parse_feed_adapters(&payload.balance_adapters)
        .map_err(FeedError::Invalid)?;
    let coding_plan_adapters =
        crate::services::quota_adapters::parse_feed_adapters(&payload.coding_plan_adapters)
            .map_err(FeedError::Invalid)?;

    Ok(VerifiedFeed {
        version: env.version,
        payload: raw,
        pricing: payload.pricing,
        balance_adapters,
        coding_plan_adapters,
    })
}

fn validate_payload(p: &FeedPayload) -> Result<(), FeedError> {
    if p.schema != FEED_SCHEMA {
        return Err(FeedError::IncompatibleSchema(p.schema));
    }
    for (name, meta) in &p.vendors {
        if name.trim().is_empty() {
            return Err(FeedError::Invalid("vendor with empty name".into()));
        }
        validate_vendor(name, meta).map_err(FeedError::Invalid)?;
    }
    for (app, presets) in &p.presets {
        if !PRESET_APPS.contains(&app.as_str()) {
            return Err(FeedError::Invalid(format!("unknown preset app {app}")));
        }
        for preset in presets {
            match preset.get("name").and_then(Value::as_str) {
                Some(n) if !n.trim().is_empty() => {}
                _ => return Err(FeedError::Invalid(format!("{app} preset without a name"))),
            }
        }
    }
    if let Some(pricing) = &p.pricing {
        pricing.validate().map_err(FeedError::Invalid)?;
    }
    Ok(())
}

fn embedded_public_key() -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(PRESET_FEED_PUBLIC_KEY)
        .unwrap_or_default()
}

// ── cache ────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheFile {
    fetched_at: i64,
    envelope: FeedEnvelope,
}

fn cache_path(dir: &Path) -> PathBuf {
    dir.join(CACHE_FILE)
}

/// Load and re-verify the cached feed. Any problem → `None` (bundled data).
fn load_cache(dir: &Path, public_key: &[u8], app_version: &str) -> Option<(VerifiedFeed, i64)> {
    let text = std::fs::read_to_string(cache_path(dir)).ok()?;
    let cache: CacheFile = match serde_json::from_str(&text) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("[PresetFeed] ignoring unreadable cache: {e}");
            return None;
        }
    };
    match verify_envelope(&cache.envelope, public_key, app_version) {
        Ok(feed) => Some((feed, cache.fetched_at)),
        Err(e) => {
            log::warn!("[PresetFeed] ignoring cached feed: {e}");
            None
        }
    }
}

fn write_cache(dir: &Path, envelope: &FeedEnvelope, fetched_at: i64) -> Result<(), AppError> {
    std::fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
    let text = serde_json::to_string_pretty(&CacheFile {
        fetched_at,
        envelope: envelope.clone(),
    })
    .map_err(|e| AppError::Message(e.to_string()))?;
    crate::config::atomic_write(&cache_path(dir), text.as_bytes())
}

// ── state ────────────────────────────────────────────────────

#[derive(Default)]
struct FeedState {
    active: Option<VerifiedFeed>,
    fetched_at: Option<i64>,
    last_checked_at: Option<i64>,
    last_error: Option<String>,
}

static STATE: RwLock<FeedState> = RwLock::new(FeedState {
    active: None,
    fetched_at: None,
    last_checked_at: None,
    last_error: None,
});

fn state() -> std::sync::RwLockReadGuard<'static, FeedState> {
    STATE.read().unwrap_or_else(|e| e.into_inner())
}

fn state_mut() -> std::sync::RwLockWriteGuard<'static, FeedState> {
    STATE.write().unwrap_or_else(|e| e.into_inner())
}

/// Status + verified payload for the frontend.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PresetFeedStatus {
    /// "Preset updates: Automatic" (true) / "Off" (false)
    pub enabled: bool,
    pub url: String,
    pub default_url: String,
    /// Version of the feed in use; `None` = bundled presets only
    pub version: Option<u32>,
    /// When the feed in use was downloaded (ms since epoch)
    pub last_updated_at: Option<i64>,
    /// Last check attempt in this session (ms since epoch)
    pub last_checked_at: Option<i64>,
    /// Why the last check did not update the feed
    pub last_error: Option<String>,
    /// Verified payload (registry `vendors`, `presets`, `pricing`, `balanceAdapters`);
    /// `None` when updates are off or no feed has verified
    pub payload: Option<Value>,
}

pub fn feed_enabled() -> bool {
    crate::settings::get_settings()
        .preset_feed_enabled
        .unwrap_or(true)
}

pub fn feed_url() -> String {
    crate::settings::get_settings()
        .preset_feed_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_PRESET_FEED_URL.to_string())
}

pub fn status() -> PresetFeedStatus {
    let enabled = feed_enabled();
    let s = state();
    let active = s.active.as_ref().filter(|_| enabled);
    PresetFeedStatus {
        enabled,
        url: feed_url(),
        default_url: DEFAULT_PRESET_FEED_URL.to_string(),
        version: active.map(|f| f.version),
        last_updated_at: active.and(s.fetched_at),
        last_checked_at: s.last_checked_at,
        last_error: s.last_error.clone(),
        payload: active.map(|f| f.payload.clone()),
    }
}

/// Make a verified feed the active one: balance and coding-plan adapters,
/// pricing rows, state.
fn activate(feed: VerifiedFeed, fetched_at: i64, db: Option<&Database>) {
    crate::services::balance::set_feed_adapters(feed.balance_adapters.clone());
    crate::services::quota_adapters::set_feed_adapters(feed.coding_plan_adapters.clone());
    if let (Some(db), Some(pricing)) = (db, &feed.pricing) {
        match db.apply_feed_pricing(pricing) {
            Ok(()) => log::info!("[PresetFeed] applied {} pricing rows", pricing.len()),
            Err(e) => log::warn!("[PresetFeed] failed to apply pricing rows: {e}"),
        }
    }
    let mut s = state_mut();
    s.active = Some(feed);
    s.fetched_at = Some(fetched_at);
}

/// Startup: load the verified cache (no network). Safe to call offline. The
/// cache is loaded even when updates are off, so turning them back on needs no
/// restart; while off, [`status`] hides it and the balance lookup ignores it.
pub fn init_from_cache(db: Option<&Database>) {
    let db = db.filter(|_| feed_enabled());
    let dir = crate::config::get_app_config_dir();
    if let Some((feed, fetched_at)) =
        load_cache(&dir, &embedded_public_key(), env!("CARGO_PKG_VERSION"))
    {
        log::info!("[PresetFeed] using cached feed v{}", feed.version);
        activate(feed, fetched_at, db);
    }
}

async fn download(url: &str) -> Result<FeedEnvelope, String> {
    let parsed = url::Url::parse(url).map_err(|e| format!("invalid feed URL: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("feed URL must use https".into());
    }
    let mut resp = crate::proxy::http_client::get()
        .get(parsed)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("network error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("network error: {e}"))?
    {
        if body.len() + chunk.len() > MAX_FEED_BYTES {
            return Err("feed is too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|e| FeedError::Malformed(e.to_string()).to_string())
}

/// Accept a downloaded envelope if it verifies and is not older than the active
/// feed. Returns whether the active feed changed.
fn accept(
    envelope: &FeedEnvelope,
    public_key: &[u8],
    app_version: &str,
    current: Option<u32>,
) -> Result<Option<VerifiedFeed>, FeedError> {
    let feed = verify_envelope(envelope, public_key, app_version)?;
    match current {
        Some(cached) if feed.version < cached => Err(FeedError::Stale {
            cached,
            fetched: feed.version,
        }),
        Some(cached) if feed.version == cached => Ok(None),
        _ => Ok(Some(feed)),
    }
}

/// Fetch, verify, cache and activate. Errors are recorded in the status; the
/// active feed (or the bundled data) stays in use.
pub async fn check_now(db: Option<Arc<Database>>) -> PresetFeedStatus {
    if !feed_enabled() {
        return status();
    }
    let now = chrono::Utc::now().timestamp_millis();
    let current = state().active.as_ref().map(|f| f.version);
    let result = match download(&feed_url()).await {
        Err(e) => Err(e),
        Ok(envelope) => match accept(
            &envelope,
            &embedded_public_key(),
            env!("CARGO_PKG_VERSION"),
            current,
        ) {
            Err(e) => Err(e.to_string()),
            Ok(None) => Ok(false),
            Ok(Some(feed)) => {
                if let Err(e) = write_cache(&crate::config::get_app_config_dir(), &envelope, now) {
                    log::warn!("[PresetFeed] failed to cache feed: {e}");
                }
                log::info!("[PresetFeed] activated feed v{}", feed.version);
                activate(feed, now, db.as_deref());
                Ok(true)
            }
        },
    };
    {
        let mut s = state_mut();
        s.last_checked_at = Some(now);
        match &result {
            Ok(false) => {
                // Same version re-confirmed: it is current as of now.
                s.fetched_at = Some(now);
                s.last_error = None;
            }
            Ok(true) => s.last_error = None,
            Err(e) => {
                log::warn!("[PresetFeed] check failed, keeping current presets: {e}");
                s.last_error = Some(e.clone());
            }
        }
    }
    status()
}

/// Background task: refresh once a day while the app runs. Emits
/// `preset-feed-updated` when a new feed becomes active.
pub fn spawn_daily_refresh(app: tauri::AppHandle, db: Arc<Database>) {
    use tauri::Emitter;
    tauri::async_runtime::spawn(async move {
        loop {
            let due = {
                let s = state();
                let last = s.last_checked_at.or(s.fetched_at).unwrap_or(0);
                chrono::Utc::now().timestamp_millis() - last >= REFRESH_INTERVAL_MS
            };
            if feed_enabled() && due {
                let before = state().active.as_ref().map(|f| f.version);
                let status = check_now(Some(db.clone())).await;
                if status.version != before {
                    let _ = app.emit("preset-feed-updated", status.version);
                }
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;

    struct Keys {
        pair: Ed25519KeyPair,
    }

    impl Keys {
        fn new() -> Self {
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            Self {
                pair: Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap(),
            }
        }

        fn public(&self) -> Vec<u8> {
            self.pair.public_key().as_ref().to_vec()
        }

        fn sign(&self, version: u32, min: &str, payload: &Value) -> FeedEnvelope {
            let mut env = FeedEnvelope {
                version,
                min_app_version: min.into(),
                payload: payload.to_string(),
                signature: String::new(),
            };
            env.signature = base64::engine::general_purpose::STANDARD
                .encode(self.pair.sign(&signed_message(&env)).as_ref());
            env
        }
    }

    fn payload() -> Value {
        json!({
            "schema": 1,
            "vendors": { "DeepSeek": { "apiKeyUrl": "https://platform.deepseek.com/keys", "isPartner": true } },
            "presets": { "claude": [ { "name": "NewVendor", "websiteUrl": "https://new.example", "settingsConfig": { "env": {} } } ] },
            "pricing": { "models": [ { "id": "feed-model-1", "name": "Feed Model", "input": "1", "output": "2", "cacheRead": "0.1", "cacheWrite": "1.25" } ] },
            "balanceAdapters": [ { "id": "acme", "hosts": ["api.acme.example"], "url": "https://api.acme.example/balance", "remaining": { "path": "left" } } ],
            "codingPlanAdapters": [ coding_plan_adapter() ]
        })
    }

    /// A FEAT-15 coding-plan adapter: two requests, tier table, rolling window.
    fn coding_plan_adapter() -> Value {
        json!({
            "id": "acme-plan",
            "hosts": ["api.acme.example/coding"],
            "requires": ["apiKey"],
            "noResultMessage": "No plan",
            "requests": [
                {
                    "label": "plan",
                    "url": "https://api.acme.example/plan",
                    "headers": { "Authorization": "Bearer {apiKey}" },
                    "onEmpty": "continue",
                    "root": { "path": "data", "required": true },
                    "tiers": [{
                        "each": "windows",
                        "emit": [{
                            "tierFrom": { "path": "kind", "ignoreCase": true, "table": { "5h": "five_hour", "week": "weekly_limit" } },
                            "utilization": { "remaining": { "path": "left" }, "limit": { "path": "max" } },
                            "resetsAt": { "path": "startedAt", "format": "epochSeconds", "addSeconds": 18000 }
                        }]
                    }]
                },
                {
                    "url": "{baseUrl}",
                    "headers": { "Authorization": "Bearer {apiKey}" },
                    "tiers": [{ "at": "usage", "emit": [{ "tier": "monthly", "utilization": { "percent": { "path": "pct" } } }] }]
                }
            ]
        })
    }

    #[test]
    fn valid_feed_verifies() {
        let keys = Keys::new();
        let feed =
            verify_envelope(&keys.sign(3, "3.0.0", &payload()), &keys.public(), "3.17.0").unwrap();
        assert_eq!(feed.version, 3);
        assert_eq!(feed.payload["vendors"]["DeepSeek"]["isPartner"], true);
        assert_eq!(feed.balance_adapters.len(), 1);
        assert_eq!(feed.coding_plan_adapters.len(), 1);
        assert_eq!(feed.pricing.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn tampered_feed_is_rejected() {
        let keys = Keys::new();
        let good = keys.sign(3, "3.0.0", &payload());

        let mut tampered = good.clone();
        tampered.payload = tampered
            .payload
            .replace("platform.deepseek.com", "evil.example");
        assert_eq!(
            verify_envelope(&tampered, &keys.public(), "3.17.0").unwrap_err(),
            FeedError::BadSignature
        );
        // version and min_app_version are covered by the signature too
        let mut bumped = good.clone();
        bumped.version = 99;
        assert!(verify_envelope(&bumped, &keys.public(), "3.17.0").is_err());
        let mut lowered = good.clone();
        lowered.min_app_version = "1.0.0".into();
        assert!(verify_envelope(&lowered, &keys.public(), "3.17.0").is_err());
        // another key
        assert_eq!(
            verify_envelope(&good, &Keys::new().public(), "3.17.0").unwrap_err(),
            FeedError::BadSignature
        );
        // garbage signature
        let mut garbage = good;
        garbage.signature = "not base64!".into();
        assert!(verify_envelope(&garbage, &keys.public(), "3.17.0").is_err());
    }

    #[test]
    fn schema_and_min_version_are_enforced() {
        let keys = Keys::new();
        let mut future = payload();
        future["schema"] = json!(2);
        future["somethingNew"] = json!(true);
        assert_eq!(
            verify_envelope(&keys.sign(1, "3.0.0", &future), &keys.public(), "3.17.0").unwrap_err(),
            FeedError::IncompatibleSchema(2)
        );
        assert_eq!(
            verify_envelope(
                &keys.sign(1, "3.18.0", &payload()),
                &keys.public(),
                "3.17.0"
            )
            .unwrap_err(),
            FeedError::AppTooOld("3.18.0".into())
        );
        // pre-release builds compare on the release number
        assert!(verify_envelope(
            &keys.sign(1, "3.18.0", &payload()),
            &keys.public(),
            "3.18.0-beta.1"
        )
        .is_ok());
        assert!(matches!(
            verify_envelope(&keys.sign(1, "soon", &payload()), &keys.public(), "3.17.0"),
            Err(FeedError::Malformed(_))
        ));
    }

    #[test]
    fn bundled_vendor_registry_is_a_valid_feed_vendors_section() {
        // The feed ships `vendors` in the REF-18 registry.json shape: every
        // bundled entry (endpoints, models, defaults, overrides) must pass.
        let registry: serde_json::Map<String, Value> =
            serde_json::from_str(include_str!("../../../src/config/vendors/registry.json"))
                .unwrap();
        assert!(!registry.is_empty());
        for (name, entry) in &registry {
            validate_vendor(name, entry.as_object().unwrap()).unwrap();
        }
        let keys = Keys::new();
        let p = json!({"schema": 1, "vendors": registry});
        assert!(verify_envelope(&keys.sign(1, "3.0.0", &p), &keys.public(), "3.17.0").is_ok());
    }

    #[test]
    fn feed_cannot_reach_user_providers_or_carry_bad_rows() {
        let keys = Keys::new();
        let cases = [
            // no field addresses user providers; unknown fields reject the feed
            json!({"schema": 1, "providers": {"claude": {"default": {"settingsConfig": {}}}}}),
            json!({"schema": 1, "presets": {"providers": [{"name": "x"}]}}),
            json!({"schema": 1, "presets": {"claude": [{"settingsConfig": {}}]}}),
            json!({"schema": 1, "vendors": {"X": {"settingsConfig": {}}}}),
            json!({"schema": 1, "vendors": {"X": {"isPartner": "yes"}}}),
            // registry entry schema (REF-18)
            json!({"schema": 1, "vendors": {"X": {"endpoints": {"grpc": {"baseUrl": "https://x"}}}}}),
            json!({"schema": 1, "vendors": {"X": {"endpoints": {"anthropic": {"baseUrl": "http://x"}}}}}),
            json!({"schema": 1, "vendors": {"X": {"endpoints": {"anthropic": {}}}}}),
            json!({"schema": 1, "vendors": {"X": {"endpoints": {"anthropic": {"baseUrl": "https://x", "apiKey": "k"}}}}}),
            json!({"schema": 1, "vendors": {"X": {"endpoints": {"anthropic": {"baseUrl": "https://x", "endpointCandidates": ["ftp://x"]}}}}}),
            json!({"schema": 1, "vendors": {"X": {"models": [{"name": "no id"}]}}}),
            json!({"schema": 1, "vendors": {"X": {"overrides": {"providers": {}}}}}),
            json!({"schema": 1, "vendors": {"X": {"defaults": {"codex": "x"}}}}),
            json!({"schema": 1, "vendors": {"X": {"apps": ["claude", "vscode"]}}}),
            json!({"schema": 1, "pricing": {"models": [{"id": "m", "name": "m", "input": "-1", "output": "1", "cacheRead": "0", "cacheWrite": "0"}]}}),
            json!({"schema": 1, "balanceAdapters": [{"id": "x", "hosts": ["a.example"], "url": "https://b.example/"}]}),
        ];
        // coding-plan adapters (FEAT-15): strict schema, https, no secrets in templates
        let mut bad_plans: Vec<Value> = Vec::new();
        let mut unknown = coding_plan_adapter();
        unknown["requests"][0]["script"] = json!("fetch('https://evil.example')");
        bad_plans.push(unknown);
        let mut http = coding_plan_adapter();
        http["requests"][0]["url"] = json!("http://api.acme.example/plan");
        bad_plans.push(http);
        let mut secret = coding_plan_adapter();
        secret["requests"][0]["headers"]["X-Sk"] = json!("{secretAccessKey}");
        bad_plans.push(secret);
        let mut tier = coding_plan_adapter();
        tier["requests"][1]["tiers"][0]["emit"][0]["tier"] = json!("forever");
        bad_plans.push(tier);
        let mut templated_host = coding_plan_adapter();
        templated_host["requests"][1]["url"] = json!("https://{apiKey}.evil.example/");
        bad_plans.push(templated_host);
        let cases = cases.into_iter().chain(
            bad_plans
                .into_iter()
                .map(|a| json!({"schema": 1, "codingPlanAdapters": [a]})),
        );
        for p in cases {
            assert!(
                matches!(
                    verify_envelope(&keys.sign(1, "3.0.0", &p), &keys.public(), "3.17.0"),
                    Err(FeedError::Invalid(_))
                ),
                "{p}"
            );
        }
    }

    #[test]
    fn applying_a_feed_leaves_user_providers_and_user_prices_alone() {
        let db = Database::memory().unwrap();
        let conn_count = |sql: &str| -> i64 {
            db.conn
                .lock()
                .unwrap()
                .query_row(sql, [], |r| r.get(0))
                .unwrap()
        };
        // A user provider named like a vendor the feed modifies.
        let user = crate::provider::Provider::with_id(
            "mine".into(),
            "DeepSeek".into(),
            json!({"env": {"ANTHROPIC_BASE_URL": "https://my.proxy.example"}}),
            Some("https://my.example".into()),
        );
        db.save_provider("claude", &user).unwrap();
        let providers_before = db.get_all_providers("claude").unwrap();
        let provider_rows = conn_count("SELECT COUNT(*) FROM providers");

        // A user-edited price must survive a feed repair that targets the old value.
        db.conn.lock().unwrap().execute_batch(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million) VALUES ('user-model', 'Mine', '9', '9', '0', '0')",
        )
        .unwrap();
        let keys = Keys::new();
        let mut p = payload();
        p["pricing"]["repairs"] = json!([{
            "id": "user-model", "name": "Feed", "input": "1", "output": "1", "cacheRead": "0", "cacheWrite": "0",
            "oldInput": "2", "oldOutput": "2", "oldCacheRead": "0", "oldCacheWrite": "0"
        }]);
        let feed = verify_envelope(&keys.sign(1, "3.0.0", &p), &keys.public(), "3.17.0").unwrap();
        db.apply_feed_pricing(feed.pricing.as_ref().unwrap())
            .unwrap();

        assert_eq!(conn_count("SELECT COUNT(*) FROM providers"), provider_rows);
        let providers_after = db.get_all_providers("claude").unwrap();
        assert_eq!(
            serde_json::to_value(&providers_after).unwrap(),
            serde_json::to_value(&providers_before).unwrap()
        );
        assert_eq!(
            conn_count("SELECT COUNT(*) FROM model_pricing WHERE model_id = 'feed-model-1'"),
            1
        );
        assert_eq!(
            conn_count("SELECT COUNT(*) FROM model_pricing WHERE model_id = 'user-model' AND display_name = 'Mine'"),
            1
        );
    }

    #[test]
    fn cache_is_reverified_and_offline_start_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let keys = Keys::new();
        // offline / first start: no cache → bundled data
        assert!(load_cache(dir.path(), &keys.public(), "3.17.0").is_none());

        let env = keys.sign(4, "3.0.0", &payload());
        write_cache(dir.path(), &env, 1_700_000_000_000).unwrap();
        let (feed, at) = load_cache(dir.path(), &keys.public(), "3.17.0").unwrap();
        assert_eq!((feed.version, at), (4, 1_700_000_000_000));

        // edit the cached payload on disk → rejected, bundled data used
        let path = cache_path(dir.path());
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("new.example", "evil.example")).unwrap();
        assert!(load_cache(dir.path(), &keys.public(), "3.17.0").is_none());

        // corrupt file → bundled data
        std::fs::write(&path, "{").unwrap();
        assert!(load_cache(dir.path(), &keys.public(), "3.17.0").is_none());
    }

    #[test]
    fn older_feeds_do_not_replace_newer_ones() {
        let keys = Keys::new();
        let pk = keys.public();
        assert!(
            accept(&keys.sign(5, "3.0.0", &payload()), &pk, "3.17.0", None)
                .unwrap()
                .is_some()
        );
        assert!(
            accept(&keys.sign(5, "3.0.0", &payload()), &pk, "3.17.0", Some(5))
                .unwrap()
                .is_none()
        );
        assert!(
            accept(&keys.sign(6, "3.0.0", &payload()), &pk, "3.17.0", Some(5))
                .unwrap()
                .is_some()
        );
        assert_eq!(
            accept(&keys.sign(4, "3.0.0", &payload()), &pk, "3.17.0", Some(5)).unwrap_err(),
            FeedError::Stale {
                cached: 5,
                fetched: 4
            }
        );
    }

    /// A feed produced by `scripts/sign-preset-feed.mjs` (payload + sign, with a
    /// throw-away key whose private half was deleted) verifies here, so the
    /// maintainer script and the app agree on the signed message format.
    #[test]
    fn feed_signed_by_the_maintainer_script_verifies() {
        const FIXTURE_PUBLIC_KEY: &str = "WgMAeTk+b/adat9ctHo14eOuQiTH/c6/q2gX/PS7v/g=";
        let env: FeedEnvelope = serde_json::from_str(include_str!(
            "../../tests/fixtures/preset_feed/signed-feed.json"
        ))
        .unwrap();
        let pk = base64::engine::general_purpose::STANDARD
            .decode(FIXTURE_PUBLIC_KEY)
            .unwrap();
        let feed = verify_envelope(&env, &pk, "3.17.0").unwrap();
        assert_eq!(feed.payload["presets"]["claude"][0]["name"], "Feed Sample");
        // the bundled balance adapters round-trip through the feed
        assert_eq!(feed.balance_adapters.len(), 6);
        // signed before FEAT-15 added the section: none in this fixture
        assert!(feed.coding_plan_adapters.is_empty());
        // the placeholder app key does not accept it
        assert_eq!(
            verify_envelope(&env, &embedded_public_key(), "3.17.0").unwrap_err(),
            FeedError::BadSignature
        );
    }

    #[test]
    fn embedded_key_is_a_valid_ed25519_public_key() {
        assert_eq!(embedded_public_key().len(), 32);
        assert!(DEFAULT_PRESET_FEED_URL.starts_with("https://"));
    }
}

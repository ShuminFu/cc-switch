//! Cross-device usage totals (SYNC-F4).
//!
//! Only daily usage totals are shared, never request logs: each device that
//! opts in (`syncCategories.usage`) uploads its own per-day, per-app totals
//! under its device id in a separate `usage.json` sync artifact. The upload
//! merges into the remote bundle, so other devices' entries are kept. A
//! downloaded bundle is stored in a sidecar file (`usage-devices.json`), not
//! in the database, so it never feeds back into this device's own usage
//! tables or the next upload of its database.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::fresh_input_sql;
use crate::services::sync_protocol::{LocalSnapshot, SyncManifest};
use crate::services::usage_stats::effective_usage_log_filter;

/// Artifact name in the sync manifest.
pub(crate) const REMOTE_USAGE_JSON: &str = "usage.json";
const BUNDLE_VERSION: u32 = 1;
const DEVICE_ID_FILE: &str = "device-id";
const SIDECAR_FILE: &str = "usage-devices.json";
/// Fingerprint of the totals this device last shared (SYNC-F4 refresh check).
const SHARED_FINGERPRINT_FILE: &str = "usage-shared-fingerprint";
/// Days of history each device shares (keeps the artifact small).
const SHARED_DAYS: i64 = 400;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UsageDay {
    /// Local calendar date of the device, `YYYY-MM-DD`
    pub date: String,
    pub app_type: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceUsage {
    pub device_name: String,
    /// RFC 3339
    pub updated_at: String,
    #[serde(default)]
    pub days: Vec<UsageDay>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UsageBundle {
    pub version: u32,
    /// device id → that device's totals
    #[serde(default)]
    pub devices: BTreeMap<String, DeviceUsage>,
}

impl UsageBundle {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, AppError> {
        serde_json::from_slice(bytes).map_err(|e| AppError::Json {
            path: REMOTE_USAGE_JSON.to_string(),
            source: e,
        })
    }

    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>, AppError> {
        serde_json::to_vec(self).map_err(|source| AppError::JsonSerialize { source })
    }
}

/// Stable random id of this installation, created on first use. Kept next to
/// the database but outside it, so a restored or synced database never changes it.
pub(crate) fn device_id() -> String {
    let path = crate::config::get_app_config_dir().join(DEVICE_ID_FILE);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let id = existing.trim();
        if !id.is_empty()
            && id.len() <= 64
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return id.to_string();
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = std::fs::write(&path, &id) {
        log::warn!("[UsageSync] failed to persist device id: {e}");
    }
    id
}

/// This device's per-day, per-app totals: rolled-up days plus request logs
/// that are not rolled up yet (duplicates filtered like the usage dashboard).
pub(crate) fn local_daily_usage(db: &Database) -> Result<Vec<UsageDay>, AppError> {
    let conn = lock_conn!(db.conn);
    let since = (chrono::Local::now() - chrono::Duration::days(SHARED_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    let sql = format!(
        "SELECT d, a, SUM(req), SUM(inp), SUM(outp), SUM(cr), SUM(cc), SUM(cost) FROM (
            SELECT r.date AS d, r.app_type AS a, r.request_count AS req,
                   {rollup_in} AS inp, r.output_tokens AS outp,
                   r.cache_read_tokens AS cr, r.cache_creation_tokens AS cc,
                   CAST(r.total_cost_usd AS REAL) AS cost
            FROM usage_daily_rollups r
            UNION ALL
            SELECT date(l.created_at, 'unixepoch', 'localtime'), l.app_type, 1,
                   {log_in}, l.output_tokens, l.cache_read_tokens, l.cache_creation_tokens,
                   CAST(l.total_cost_usd AS REAL)
            FROM proxy_request_logs l
            WHERE {filter}
        ) WHERE d >= ?1
        GROUP BY d, a ORDER BY d, a",
        rollup_in = fresh_input_sql("r"),
        log_in = fresh_input_sql("l"),
        filter = effective_usage_log_filter("l"),
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([since], |row| {
            let n = |i: usize| -> rusqlite::Result<u64> {
                Ok(row.get::<_, Option<i64>>(i)?.unwrap_or(0).max(0) as u64)
            };
            Ok(UsageDay {
                date: row.get(0)?,
                app_type: row.get(1)?,
                requests: n(2)?,
                input_tokens: n(3)?,
                output_tokens: n(4)?,
                cache_read_tokens: n(5)?,
                cache_creation_tokens: n(6)?,
                cost_usd: row.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
            })
        })
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// Stable fingerprint of this device's shareable totals.
pub(crate) fn usage_fingerprint(days: &[UsageDay]) -> String {
    let bytes = serde_json::to_vec(days).unwrap_or_default();
    crate::services::sync_protocol::sha256_hex(&bytes)
}

fn fingerprint_path() -> PathBuf {
    crate::config::get_app_config_dir().join(SHARED_FINGERPRINT_FILE)
}

/// Remember what this device last uploaded, after the upload succeeded.
pub(crate) fn record_shared_usage(fingerprint: &str) {
    if let Err(e) = crate::config::atomic_write(&fingerprint_path(), fingerprint.as_bytes()) {
        log::debug!("[UsageSync] failed to store shared usage fingerprint: {e}");
    }
}

/// Usage sharing is on and this device's totals changed since they were last
/// uploaded. Auto-sync then uploads even when the config snapshot is
/// unchanged, so other devices see fresh totals (SYNC-F4).
pub(crate) fn shared_usage_stale(db: &Database) -> bool {
    if !crate::settings::effective_sync_categories().usage {
        return false;
    }
    let Ok(days) = local_daily_usage(db) else {
        return false;
    };
    let last = std::fs::read_to_string(fingerprint_path()).unwrap_or_default();
    last.trim() != usage_fingerprint(&days)
}

/// Replace this device's entry in `remote` (other devices are kept).
pub(crate) fn merge_device(
    remote: Option<UsageBundle>,
    device_id: &str,
    device_name: &str,
    days: Vec<UsageDay>,
) -> UsageBundle {
    let mut bundle = remote.unwrap_or_default();
    bundle.version = BUNDLE_VERSION;
    bundle.devices.insert(
        device_id.to_string(),
        DeviceUsage {
            device_name: device_name.to_string(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            days,
        },
    );
    bundle
}

fn sidecar_path() -> PathBuf {
    crate::config::get_app_config_dir().join(SIDECAR_FILE)
}

/// Remember the latest remote bundle for the dashboard.
pub(crate) fn save_remote_bundle(bundle: &UsageBundle) {
    let result = bundle
        .to_bytes()
        .and_then(|bytes| crate::config::atomic_write(&sidecar_path(), &bytes));
    if let Err(e) = result {
        log::warn!("[UsageSync] failed to store remote usage: {e}");
    }
}

pub(crate) fn load_remote_bundle() -> Option<UsageBundle> {
    std::fs::read(sidecar_path())
        .ok()
        .and_then(|bytes| UsageBundle::parse(&bytes).ok())
}

// ─── Sync integration ────────────────────────────────────────

/// Whether an upload needs the previous remote usage.json (to merge into it).
pub(crate) fn upload_needs_remote_usage(previous: Option<&SyncManifest>) -> bool {
    crate::settings::effective_sync_categories().usage
        && previous.is_some_and(|m| m.artifacts.contains_key(REMOTE_USAGE_JSON))
}

/// Add the usage artifact to an upload. Sharing on: merge this device's
/// totals into the previous remote bundle (`previous_usage`, still encrypted
/// if the remote is). Sharing off: keep the remote bundle untouched so other
/// devices' totals survive, when it can be reused as is.
///
/// Returns the fingerprint of the totals attached (sharing on), to pass to
/// [`record_shared_usage`] once the upload succeeded.
pub(crate) fn attach_to_snapshot(
    db: &Database,
    snapshot: &mut LocalSnapshot,
    previous: Option<&SyncManifest>,
    previous_usage: Option<Vec<u8>>,
) -> Result<Option<String>, AppError> {
    let passphrase = crate::services::sync_protocol::configured_sync_passphrase();
    if crate::settings::effective_sync_categories().usage {
        let remote = match (previous, previous_usage) {
            (Some(prev), Some(bytes)) => {
                match crate::services::sync_protocol::decrypt_artifact(
                    prev,
                    bytes,
                    passphrase.as_deref(),
                )
                .and_then(|plain| UsageBundle::parse(&plain))
                {
                    Ok(bundle) => Some(bundle),
                    Err(e) => {
                        log::warn!("[UsageSync] remote usage unreadable, starting over: {e}");
                        None
                    }
                }
            }
            _ => None,
        };
        let name = snapshot.manifest.device_name.clone();
        let days = local_daily_usage(db)?;
        let fingerprint = usage_fingerprint(&days);
        let merged = merge_device(remote, &device_id(), &name, days);
        save_remote_bundle(&merged);
        snapshot.attach_usage(merged.to_bytes()?, passphrase.as_deref())?;
        return Ok(Some(fingerprint));
    }
    if let Some(prev) = previous {
        if let Some(meta) = prev.artifacts.get(REMOTE_USAGE_JSON) {
            // Reusable only when it sits under a content-addressed name and
            // matches this upload's encryption
            if meta.path.is_some() && prev.encryption == snapshot.manifest.encryption {
                snapshot.carry_usage(meta.clone())?;
            }
        }
    }
    Ok(None)
}

/// Store a downloaded usage.json for the dashboard (best effort).
pub(crate) fn store_downloaded(manifest: &SyncManifest, bytes: Vec<u8>) {
    let passphrase = crate::services::sync_protocol::configured_sync_passphrase();
    match crate::services::sync_protocol::decrypt_artifact(manifest, bytes, passphrase.as_deref())
        .and_then(|plain| UsageBundle::parse(&plain))
    {
        Ok(bundle) => save_remote_bundle(&bundle),
        Err(e) => log::warn!("[UsageSync] downloaded usage unreadable: {e}"),
    }
}

// ─── Dashboard ───────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeviceUsageTotals {
    pub device_id: String,
    pub device_name: String,
    pub is_this_device: bool,
    /// RFC 3339; None for this device (always live)
    pub updated_at: Option<String>,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DailyDeviceUsage {
    pub date: String,
    pub device_id: String,
    pub requests: u64,
    pub tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CrossDeviceUsage {
    /// Whether this device shares its usage (`syncCategories.usage`)
    pub sharing_enabled: bool,
    /// Per-device totals over the period, this device first
    pub devices: Vec<DeviceUsageTotals>,
    /// Per-day, per-device totals (dates ascending)
    pub daily: Vec<DailyDeviceUsage>,
}

/// Combine this device's live totals with the last downloaded remote bundle.
pub(crate) fn cross_device_usage(
    local_days: &[UsageDay],
    this_id: &str,
    this_name: &str,
    remote: Option<&UsageBundle>,
    since: &str,
    sharing_enabled: bool,
) -> CrossDeviceUsage {
    let mut devices = Vec::new();
    let mut daily: BTreeMap<(String, String), DailyDeviceUsage> = BTreeMap::new();
    let mut add = |id: &str, name: &str, updated: Option<String>, days: &[UsageDay], me: bool| {
        let mut totals = DeviceUsageTotals {
            device_id: id.to_string(),
            device_name: name.to_string(),
            is_this_device: me,
            updated_at: updated,
            requests: 0,
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            cost_usd: 0.0,
        };
        for day in days.iter().filter(|d| d.date.as_str() >= since) {
            totals.requests += day.requests;
            totals.input_tokens += day.input_tokens;
            totals.output_tokens += day.output_tokens;
            totals.cache_read_tokens += day.cache_read_tokens;
            totals.cache_creation_tokens += day.cache_creation_tokens;
            totals.cost_usd += day.cost_usd;
            let entry = daily
                .entry((day.date.clone(), id.to_string()))
                .or_insert_with(|| DailyDeviceUsage {
                    date: day.date.clone(),
                    device_id: id.to_string(),
                    requests: 0,
                    tokens: 0,
                    cost_usd: 0.0,
                });
            entry.requests += day.requests;
            entry.tokens += day.input_tokens
                + day.output_tokens
                + day.cache_read_tokens
                + day.cache_creation_tokens;
            entry.cost_usd += day.cost_usd;
        }
        devices.push(totals);
    };
    add(this_id, this_name, None, local_days, true);
    if let Some(bundle) = remote {
        for (id, usage) in &bundle.devices {
            if id != this_id {
                add(
                    id,
                    &usage.device_name,
                    Some(usage.updated_at.clone()),
                    &usage.days,
                    false,
                );
            }
        }
    }
    CrossDeviceUsage {
        sharing_enabled,
        devices,
        daily: daily.into_values().collect(),
    }
}

/// Dashboard data for the last `days` days.
pub fn get_cross_device_usage(db: &Database, days: u32) -> Result<CrossDeviceUsage, AppError> {
    let since = (chrono::Local::now() - chrono::Duration::days(i64::from(days.clamp(1, 400)) - 1))
        .format("%Y-%m-%d")
        .to_string();
    let local = local_daily_usage(db)?;
    let name = crate::services::sync_protocol::detect_system_device_name()
        .unwrap_or_else(|| "This device".to_string());
    let sharing = crate::settings::effective_sync_categories().usage;
    Ok(cross_device_usage(
        &local,
        &device_id(),
        &name,
        load_remote_bundle().as_ref(),
        &since,
        sharing,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(date: &str, requests: u64, cost: f64) -> UsageDay {
        UsageDay {
            date: date.into(),
            app_type: "claude".into(),
            requests,
            input_tokens: 10,
            output_tokens: 5,
            cost_usd: cost,
            ..UsageDay::default()
        }
    }

    #[test]
    fn fingerprint_follows_the_shared_totals() {
        let a = vec![day("2026-11-01", 3, 1.0)];
        assert_eq!(usage_fingerprint(&a), usage_fingerprint(&a.clone()));
        assert_ne!(
            usage_fingerprint(&a),
            usage_fingerprint(&[day("2026-11-01", 4, 1.0)]),
            "a new request changes the fingerprint, so auto-sync refreshes the totals"
        );
    }

    #[test]
    fn merge_replaces_only_this_device() {
        let other = merge_device(None, "other", "Laptop", vec![day("2026-11-01", 3, 1.0)]);
        let merged = merge_device(
            Some(other),
            "me",
            "Desktop",
            vec![day("2026-11-02", 1, 0.5)],
        );
        assert_eq!(merged.devices.len(), 2);
        let again = merge_device(
            Some(merged),
            "me",
            "Desktop",
            vec![day("2026-11-03", 7, 2.0)],
        );
        assert_eq!(again.devices.len(), 2);
        assert_eq!(again.devices["me"].days[0].requests, 7);
        assert_eq!(again.devices["other"].days[0].requests, 3);
        let round = UsageBundle::parse(&again.to_bytes().unwrap()).unwrap();
        assert_eq!(round, again);
    }

    #[test]
    fn dashboard_combines_live_local_with_remote_devices() {
        let remote = merge_device(
            None,
            "other",
            "Laptop",
            vec![day("2026-11-01", 3, 1.0), day("2026-10-01", 9, 9.0)],
        );
        // A stale copy of this device in the bundle is ignored in favour of live data
        let remote = merge_device(
            Some(remote),
            "me",
            "Desktop",
            vec![day("2026-11-01", 100, 100.0)],
        );
        let local = vec![day("2026-11-01", 2, 0.25), day("2026-11-02", 1, 0.25)];
        let usage = cross_device_usage(&local, "me", "Desktop", Some(&remote), "2026-10-15", true);
        assert_eq!(usage.devices.len(), 2);
        assert!(usage.devices[0].is_this_device);
        assert_eq!(usage.devices[0].requests, 3);
        assert_eq!(usage.devices[1].device_name, "Laptop");
        assert_eq!(
            usage.devices[1].requests, 3,
            "days before the period are excluded"
        );
        let total: u64 = usage.devices.iter().map(|d| d.requests).sum();
        assert_eq!(total, 6);
        assert_eq!(usage.daily.len(), 3);
        assert_eq!(usage.daily[0].date, "2026-11-01");
    }

    #[test]
    fn local_daily_usage_sums_rollups_and_logs() -> Result<(), AppError> {
        let db = Database::memory()?;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count, input_tokens, output_tokens, total_cost_usd, input_token_semantics)
                 VALUES (?1, 'claude', 'p', 'm', 4, 100, 50, '1.5', 2)",
                [&today],
            )?;
            let now = chrono::Utc::now().timestamp();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                 VALUES ('r1', 'p', 'claude', 'm', 10, 5, '0.5', 1, 200, ?1)",
                [now],
            )?;
        }
        let days = local_daily_usage(&db)?;
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].requests, 5);
        assert_eq!(days[0].input_tokens, 110);
        assert_eq!(days[0].output_tokens, 55);
        assert!((days[0].cost_usd - 2.0).abs() < 1e-9);
        Ok(())
    }
}

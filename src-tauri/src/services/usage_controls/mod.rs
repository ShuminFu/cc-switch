//! Cost controls and usage observability (roadmap milestone N2, CO-01..CO-10).
//!
//! * [`budget`]: app/provider/global budgets with thresholds and
//!   notify/throttle/block actions (CO-01).
//! * [`forecast`]: month-end spend projection (CO-02).
//! * [`export`]: CSV/JSON export of the request log and daily rollups (CO-03).
//! * [`projects`]: per-project attribution (CO-04).
//! * [`quota`]: token/request meters for subscription plans (CO-06).
//! * [`webhook`]: HMAC-signed outbound webhooks (CO-07).
//! * [`digest`]: daily/weekly usage digest (CO-08).
//! * [`anomaly`]: spend/request/error-rate anomaly detection (CO-09).
//! * [`retention`]: raw-log retention and storage panel (CO-10).
//!
//! Configuration lives in the `settings` table as JSON (one key per feature),
//! so it travels with database backups. Secrets (the webhook signing key) go
//! to the OS keychain through [`crate::secrets`].

pub mod anomaly;
pub mod budget;
pub mod digest;
pub mod export;
pub mod forecast;
pub mod projects;
pub mod quota;
pub mod retention;
pub mod webhook;
pub mod webhook_format;

use crate::database::Database;
use crate::error::AppError;
use chrono::{DateTime, Local};
use serde::de::DeserializeOwned;
use serde::Serialize;

/// How often [`run_periodic`] runs while the app is open.
pub const PERIODIC_INTERVAL_SECS: u64 = 120;

/// Read a JSON value stored under `key`; missing or unparsable values yield
/// the default (a corrupt row must never break the proxy path).
pub(crate) fn load_json<T: DeserializeOwned + Default>(db: &Database, key: &str) -> T {
    match db.get_setting(key) {
        Ok(Some(raw)) => serde_json::from_str(&raw).unwrap_or_else(|e| {
            log::warn!("[usage-controls] ignoring invalid {key}: {e}");
            T::default()
        }),
        Ok(None) => T::default(),
        Err(e) => {
            log::warn!("[usage-controls] failed to read {key}: {e}");
            T::default()
        }
    }
}

pub(crate) fn save_json<T: Serialize>(db: &Database, key: &str, value: &T) -> Result<(), AppError> {
    let raw = crate::database::to_json_string(value)?;
    db.set_setting(key, &raw)
}

/// Periodic background work (budgets, anomalies, digest, daily retention).
/// Every step is best-effort: failures are logged and never propagate.
pub fn run_periodic(db: &Database, now: DateTime<Local>) {
    if let Err(e) = budget::check_thresholds(db, now) {
        log::warn!("[usage-controls] budget check failed: {e}");
    }
    if let Err(e) = anomaly::run(db, now) {
        log::warn!("[usage-controls] anomaly detection failed: {e}");
    }
    if let Err(e) = digest::run_if_due(db, now) {
        log::warn!("[usage-controls] digest failed: {e}");
    }
    if let Err(e) = retention::run_daily_if_due(db, now) {
        log::warn!("[usage-controls] daily retention failed: {e}");
    }
    // OB-07: hourly uptime rollup of the last two hours.
    if let Err(e) = db.rebuild_provider_uptime(Some(now.timestamp() - 2 * 3600)) {
        log::warn!("[usage-controls] provider uptime rollup failed: {e}");
    }
    // OB-04 / QA-07: keep the latency day cache filled (closed days only;
    // already cached days are skipped), so reports never fill it on demand.
    if let Err(e) = db.warm_latency_day_cache() {
        log::warn!("[usage-controls] warming the latency cache failed: {e}");
    }
    // PX-03: captured bodies expire after 24 h; PX-04/05 tagged logs after 30 days.
    let ts = now.timestamp();
    if let Err(e) = crate::proxy::inspector::purge_expired(db, ts) {
        log::warn!("[usage-controls] purging captured bodies failed: {e}");
    }
    if let Err(e) = crate::proxy::side_request::prune_tagged_logs(db, ts, 30) {
        log::warn!("[usage-controls] pruning replay/shadow logs failed: {e}");
    }
}

/// Local midnight of `day` as a timestamp (earliest instant on DST overlap,
/// one hour later inside a DST gap).
pub(crate) fn local_midnight_ts<Tz: chrono::TimeZone>(tz: &Tz, day: chrono::NaiveDate) -> i64 {
    let naive = day.and_hms_opt(0, 0, 0).expect("midnight is valid");
    match tz.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => dt.timestamp(),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.timestamp(),
        chrono::LocalResult::None => tz
            .from_local_datetime(&(naive + chrono::Duration::hours(1)))
            .earliest()
            .map(|dt| dt.timestamp())
            .unwrap_or_else(|| naive.and_utc().timestamp()),
    }
}

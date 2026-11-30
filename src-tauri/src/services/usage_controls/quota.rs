//! Token/request meters for subscription (non-metered) providers (CO-06).
//!
//! Plans such as Claude Pro/Max or Copilot show $0 cost; what matters is how
//! close the user is to the plan's limits. Each provider can have quota
//! windows:
//!
//! * `rolling`: the last `hours` hours (e.g. Claude's 5-hour window). Real
//!   elapsed time, so DST changes do not stretch or shrink it.
//! * `daily`: resets every day at `reset_hour` local time.
//! * `weekly`: resets every `reset_weekday` (0 = Monday) at `reset_hour`
//!   local time.
//!
//! Daily and weekly boundaries are computed on the local calendar (not by
//! adding 24 h), so they stay at the configured wall-clock hour across DST
//! transitions; a reset hour that falls in a DST gap moves to the first
//! valid instant after it.

use super::{load_json, save_json};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};

pub const QUOTAS_KEY: &str = "usage_quotas";

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuotaWindowKind {
    Rolling,
    Daily,
    Weekly,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub kind: QuotaWindowKind,
    /// Window length for `rolling` windows.
    #[serde(default)]
    pub hours: u32,
    /// Reset weekday for `weekly` windows (0 = Monday … 6 = Sunday).
    #[serde(default)]
    pub reset_weekday: u8,
    /// Local reset hour for `daily` and `weekly` windows.
    #[serde(default)]
    pub reset_hour: u8,
    #[serde(default)]
    #[cfg_attr(test, ts(type = "number | null"))]
    pub token_limit: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(type = "number | null"))]
    pub request_limit: Option<u64>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQuota {
    pub app: String,
    pub provider_id: String,
    pub windows: Vec<QuotaWindow>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindowUsage {
    pub window: QuotaWindow,
    /// Window start / next reset (unix seconds).
    #[cfg_attr(test, ts(type = "number"))]
    pub start: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub resets_at: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub tokens: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub requests: u64,
    /// Highest of token/request utilisation in percent (None without limits).
    pub percent: Option<f64>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQuotaStatus {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    pub windows: Vec<QuotaWindowUsage>,
}

impl QuotaWindow {
    pub fn validate(&self) -> Result<(), AppError> {
        let bad = |m: &str| Err(AppError::InvalidInput(m.to_string()));
        match self.kind {
            QuotaWindowKind::Rolling if self.hours == 0 || self.hours > 24 * 31 => {
                return bad("rolling quota windows need 1..744 hours")
            }
            QuotaWindowKind::Weekly if self.reset_weekday > 6 => {
                return bad("weekly reset weekday must be 0..6")
            }
            _ => {}
        }
        if self.reset_hour > 23 {
            return bad("reset hour must be 0..23");
        }
        if self.token_limit.is_none() && self.request_limit.is_none() {
            return bad("a quota window needs a token or request limit");
        }
        Ok(())
    }
}

/// First instant at or after local `naive` (handles DST gaps and overlaps).
fn resolve_local<Tz: TimeZone>(tz: &Tz, naive: NaiveDateTime) -> DateTime<Tz> {
    let mut probe = naive;
    for _ in 0..4 {
        if let Some(dt) = tz.from_local_datetime(&probe).earliest() {
            return dt;
        }
        probe += Duration::minutes(30);
    }
    tz.from_utc_datetime(&naive)
}

fn at_hour<Tz: TimeZone>(tz: &Tz, day: NaiveDate, hour: u8) -> DateTime<Tz> {
    resolve_local(
        tz,
        day.and_hms_opt(u32::from(hour.min(23)), 0, 0)
            .expect("valid hour"),
    )
}

/// `(start, next_reset)` of the window containing `now`.
pub fn window_bounds<Tz: TimeZone>(
    window: &QuotaWindow,
    now: &DateTime<Tz>,
) -> (DateTime<Tz>, DateTime<Tz>) {
    let tz = now.timezone();
    match window.kind {
        QuotaWindowKind::Rolling => {
            let len = Duration::hours(i64::from(window.hours.max(1)));
            (now.clone() - len, now.clone() + Duration::seconds(1))
        }
        QuotaWindowKind::Daily => {
            let today = now.date_naive();
            let mut start = at_hour(&tz, today, window.reset_hour);
            if start > *now {
                start = at_hour(&tz, today.pred_opt().unwrap_or(today), window.reset_hour);
            }
            let next_day = start.date_naive().succ_opt().unwrap_or(today);
            (start, at_hour(&tz, next_day, window.reset_hour))
        }
        QuotaWindowKind::Weekly => {
            let today = now.date_naive();
            let back = (7 + today.weekday().num_days_from_monday() as i64
                - i64::from(window.reset_weekday % 7))
                % 7;
            let mut start_day = today - Duration::days(back);
            let mut start = at_hour(&tz, start_day, window.reset_hour);
            if start > *now {
                start_day -= Duration::days(7);
                start = at_hour(&tz, start_day, window.reset_hour);
            }
            (
                start,
                at_hour(&tz, start_day + Duration::days(7), window.reset_hour),
            )
        }
    }
}

pub fn list_quotas(db: &Database) -> Vec<ProviderQuota> {
    load_json(db, QUOTAS_KEY)
}

pub fn save_quotas(db: &Database, quotas: &[ProviderQuota]) -> Result<(), AppError> {
    for q in quotas {
        if q.app.trim().is_empty() || q.provider_id.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "quota needs an app and a provider".into(),
            ));
        }
        for w in &q.windows {
            w.validate()?;
        }
    }
    save_json(db, QUOTAS_KEY, &quotas)
}

fn usage_between(
    db: &Database,
    app: &str,
    provider_id: &str,
    start: i64,
    end: i64,
) -> Result<(u64, u64), AppError> {
    let conn = lock_conn!(db.conn);
    let (tokens, requests): (i64, i64) = conn.query_row(
        "SELECT COALESCE(SUM(input_tokens + output_tokens + cache_read_tokens + cache_creation_tokens), 0),
                COUNT(*)
           FROM proxy_request_logs
          WHERE app_type = ?1 AND provider_id = ?2 AND created_at >= ?3 AND created_at < ?4",
        rusqlite::params![app, provider_id, start, end],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok((tokens.max(0) as u64, requests.max(0) as u64))
}

fn percent(used: u64, limit: Option<u64>) -> Option<f64> {
    limit
        .filter(|l| *l > 0)
        .map(|l| used as f64 / l as f64 * 100.0)
}

pub fn status_at<Tz: TimeZone>(
    db: &Database,
    quota: &ProviderQuota,
    now: &DateTime<Tz>,
) -> Result<ProviderQuotaStatus, AppError> {
    let provider_name = db
        .get_provider_by_id(&quota.provider_id, &quota.app)
        .ok()
        .flatten()
        .map(|p| p.name)
        .unwrap_or_else(|| quota.provider_id.clone());
    let mut windows = Vec::new();
    for w in &quota.windows {
        let (start, reset) = window_bounds(w, now);
        let end = now.timestamp() + 1;
        let (tokens, requests) =
            usage_between(db, &quota.app, &quota.provider_id, start.timestamp(), end)?;
        let pct = match (
            percent(tokens, w.token_limit),
            percent(requests, w.request_limit),
        ) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        windows.push(QuotaWindowUsage {
            window: w.clone(),
            start: start.timestamp(),
            resets_at: reset.timestamp(),
            tokens,
            requests,
            percent: pct,
        });
    }
    Ok(ProviderQuotaStatus {
        app: quota.app.clone(),
        provider_id: quota.provider_id.clone(),
        provider_name,
        windows,
    })
}

pub fn statuses(db: &Database) -> Result<Vec<ProviderQuotaStatus>, AppError> {
    let now = chrono::Local::now();
    list_quotas(db)
        .iter()
        .map(|q| status_at(db, q, &now))
        .collect()
}

#[cfg(test)]
pub(crate) mod test_tz {
    //! A US-Eastern-like zone for 2026 (no chrono-tz dependency): UTC-5,
    //! UTC-4 from 2026-03-08 02:00 to 2026-11-01 02:00 local time.
    use chrono::{FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime, TimeZone};

    #[derive(Debug, Clone, Copy)]
    pub struct Eastern;

    fn est() -> FixedOffset {
        FixedOffset::west_opt(5 * 3600).unwrap()
    }
    fn edt() -> FixedOffset {
        FixedOffset::west_opt(4 * 3600).unwrap()
    }
    fn dst_start_utc() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 3, 8)
            .unwrap()
            .and_hms_opt(7, 0, 0)
            .unwrap()
    }
    fn dst_end_utc() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 1)
            .unwrap()
            .and_hms_opt(6, 0, 0)
            .unwrap()
    }

    impl TimeZone for Eastern {
        type Offset = FixedOffset;
        fn from_offset(_: &FixedOffset) -> Self {
            Eastern
        }
        fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(12, 0, 0).unwrap())
        }
        fn offset_from_local_datetime(
            &self,
            local: &NaiveDateTime,
        ) -> MappedLocalTime<FixedOffset> {
            let as_est = *local + chrono::Duration::hours(5);
            let as_edt = *local + chrono::Duration::hours(4);
            let est_valid = self.offset_from_utc_datetime(&as_est) == est();
            let edt_valid = self.offset_from_utc_datetime(&as_edt) == edt();
            match (est_valid, edt_valid) {
                (true, true) => MappedLocalTime::Ambiguous(edt(), est()),
                (true, false) => MappedLocalTime::Single(est()),
                (false, true) => MappedLocalTime::Single(edt()),
                (false, false) => MappedLocalTime::None,
            }
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_hms_opt(12, 0, 0).unwrap())
        }
        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            if *utc >= dst_start_utc() && *utc < dst_end_utc() {
                edt()
            } else {
                est()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_tz::Eastern;
    use super::*;
    use chrono::Timelike;

    fn window(kind: QuotaWindowKind) -> QuotaWindow {
        QuotaWindow {
            kind,
            hours: 5,
            reset_weekday: 0,
            reset_hour: 9,
            token_limit: Some(1000),
            request_limit: Some(10),
        }
    }

    fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Eastern> {
        Eastern
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .unwrap()
    }

    #[test]
    fn daily_reset_stays_at_wall_clock_hour_across_dst_end() {
        let w = window(QuotaWindowKind::Daily);
        // Day before the fall-back transition: window is 25 real hours long.
        let now = local(2026, 10, 31, 20, 0);
        let (start, reset) = window_bounds(&w, &now);
        assert_eq!(start, local(2026, 10, 31, 9, 0));
        assert_eq!(reset, local(2026, 11, 1, 9, 0));
        assert_eq!(reset.hour(), 9);
        assert_eq!((reset - start).num_hours(), 25);
        // Before today's reset hour the window started yesterday.
        let (start, _) = window_bounds(&w, &local(2026, 11, 1, 8, 59));
        assert_eq!(start, local(2026, 10, 31, 9, 0));
    }

    #[test]
    fn weekly_reset_across_dst_start() {
        let mut w = window(QuotaWindowKind::Weekly);
        w.reset_weekday = 6; // Sunday
        w.reset_hour = 2; // falls into the 2026-03-08 spring-forward gap
        let now = local(2026, 3, 10, 12, 0); // Tuesday
        let (start, reset) = window_bounds(&w, &now);
        // 02:00 does not exist on Mar 8; the window starts at the first valid instant.
        assert_eq!(start, local(2026, 3, 8, 3, 0));
        assert_eq!(reset, local(2026, 3, 15, 2, 0));
        assert_eq!(reset.hour(), 2);
        // Exactly at the reset instant a new window begins.
        let (start, _) = window_bounds(&w, &reset);
        assert_eq!(start, reset);
    }

    #[test]
    fn rolling_window_is_real_elapsed_time() {
        let w = window(QuotaWindowKind::Rolling);
        let now = local(2026, 11, 1, 3, 0); // just after fall-back
        let (start, _) = window_bounds(&w, &now);
        assert_eq!((now - start).num_hours(), 5);
    }

    #[test]
    fn status_counts_tokens_and_requests_in_window() {
        let db = Database::memory().unwrap();
        let now = chrono::Local::now();
        {
            let conn = db.conn.lock().unwrap();
            for (i, ago) in [60i64, 120, 6 * 3600].iter().enumerate() {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, cache_read_tokens, latency_ms, status_code, created_at)
                     VALUES (?1, 'sub', 'claude', 'm', 100, 50, 50, 1, 200, ?2)",
                    rusqlite::params![format!("q{i}"), now.timestamp() - ago],
                )
                .unwrap();
            }
        }
        let quota = ProviderQuota {
            app: "claude".into(),
            provider_id: "sub".into(),
            windows: vec![window(QuotaWindowKind::Rolling)],
        };
        save_quotas(&db, std::slice::from_ref(&quota)).unwrap();
        let status = &statuses(&db).unwrap()[0];
        let w = &status.windows[0];
        assert_eq!((w.tokens, w.requests), (400, 2));
        // 400/1000 tokens = 40%, 2/10 requests = 20% -> the higher wins.
        assert!((w.percent.unwrap() - 40.0).abs() < 1e-9);
    }

    #[test]
    fn invalid_windows_are_rejected() {
        let mut w = window(QuotaWindowKind::Rolling);
        w.hours = 0;
        assert!(w.validate().is_err());
        let mut w = window(QuotaWindowKind::Daily);
        w.token_limit = None;
        w.request_limit = None;
        assert!(w.validate().is_err());
    }
}

//! Daily/weekly usage digest (CO-08).
//!
//! Once the configured local hour has passed, a `usage_digest` activity event
//! summarises yesterday (daily) or last Monday–Sunday (weekly): spend,
//! request count, top model by cost and the number of anomalies. The event
//! raises an OS notification only when the user enabled that kind (FEAT-15
//! per-kind setting). During quiet hours the digest waits until they end.

use super::{load_json, local_midnight_ts, save_json};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::activity::ActivityKind;
use crate::settings::QuietHours;
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

pub const DIGEST_KEY: &str = "usage_digest";
const LAST_SENT_KEY: &str = "usage_digest_last";

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DigestFrequency {
    #[default]
    Daily,
    Weekly,
}

fn default_hour() -> u8 {
    9
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestSettings {
    pub enabled: bool,
    #[serde(default)]
    pub frequency: DigestFrequency,
    /// Local hour after which the digest is sent (0..23).
    #[serde(default = "default_hour")]
    pub hour: u8,
}

impl Default for DigestSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: DigestFrequency::Daily,
            hour: default_hour(),
        }
    }
}

pub fn get_settings(db: &Database) -> DigestSettings {
    load_json(db, DIGEST_KEY)
}

pub fn save_settings(db: &Database, settings: &DigestSettings) -> Result<(), AppError> {
    if settings.hour > 23 {
        return Err(AppError::InvalidInput("digest hour must be 0..23".into()));
    }
    save_json(db, DIGEST_KEY, settings)
}

/// The period a digest sent at `now` covers: `(key, first day, day after)`.
fn period_for<Tz: TimeZone>(
    freq: DigestFrequency,
    now: &DateTime<Tz>,
) -> (String, NaiveDate, NaiveDate) {
    let today = now.date_naive();
    match freq {
        DigestFrequency::Daily => {
            let y = today.pred_opt().unwrap_or(today);
            (y.format("%Y-%m-%d").to_string(), y, today)
        }
        DigestFrequency::Weekly => {
            let this_monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
            let last_monday = this_monday - Duration::days(7);
            let iso = last_monday.iso_week();
            (
                format!("{}-W{:02}", iso.year(), iso.week()),
                last_monday,
                this_monday,
            )
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestSummary {
    pub frequency: DigestFrequency,
    pub period: String,
    pub total_cost_usd: String,
    pub request_count: u64,
    pub top_model: String,
    pub anomalies: u64,
    /// OB-07: busiest providers of the period, lowest uptime first, with
    /// their 30-day daily history.
    pub uptime: Vec<DigestUptime>,
}

/// Days of history shown per provider in the digest.
pub const UPTIME_DAYS: i64 = 30;
/// Providers listed in the digest.
const UPTIME_PROVIDERS: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestUptimeDay {
    pub date: String,
    /// `None`: no proxied request that day.
    pub pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestUptime {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    /// Uptime in the digest period, one decimal (`"99.5"`).
    pub uptime_pct: String,
    pub requests: u64,
    pub days: Vec<DigestUptimeDay>,
}

/// OB-07: uptime of the busiest providers in `[first, next)` plus their
/// history over the [`UPTIME_DAYS`] days before `next`.
fn uptime_digest<Tz: TimeZone>(
    db: &Database,
    tz: &Tz,
    first: NaiveDate,
    next: NaiveDate,
) -> Result<Vec<DigestUptime>, AppError> {
    let history_start = next - Duration::days(UPTIME_DAYS);
    let rows = db.provider_uptime_range(
        None,
        local_midnight_ts(tz, history_start),
        local_midnight_ts(tz, next),
    )?;
    let in_period = |date: &str| {
        NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok_and(|d| d >= first && d < next)
    };
    let mut out: Vec<DigestUptime> = rows
        .into_iter()
        .filter_map(|(app, p)| {
            let (s, e, r) = p
                .days
                .iter()
                .filter(|d| in_period(&d.date))
                .fold((0, 0, 0), |(s, e, r), d| {
                    (s + d.success, e + d.errors, r + d.rate_limited)
                });
            let pct = crate::database::dao::provider_uptime::uptime_pct(s, e, r)?;
            let days = (0..UPTIME_DAYS)
                .map(|i| {
                    let date = (history_start + Duration::days(i))
                        .format("%Y-%m-%d")
                        .to_string();
                    let pct = p.days.iter().find(|d| d.date == date).and_then(|d| {
                        crate::database::dao::provider_uptime::uptime_pct(
                            d.success,
                            d.errors,
                            d.rate_limited,
                        )
                    });
                    DigestUptimeDay { date, pct }
                })
                .collect();
            let provider_name = db
                .get_provider_by_id(&p.provider_id, &app)
                .ok()
                .flatten()
                .map(|pr| pr.name)
                .unwrap_or_else(|| p.provider_id.clone());
            Some(DigestUptime {
                app,
                provider_id: p.provider_id,
                provider_name,
                uptime_pct: format!("{pct:.1}"),
                requests: s + e + r,
                days,
            })
        })
        .collect();
    out.sort_by_key(|u| std::cmp::Reverse(u.requests));
    out.truncate(UPTIME_PROVIDERS);
    out.sort_by(|a, b| {
        let pct = |u: &DigestUptime| u.uptime_pct.parse::<f64>().unwrap_or(100.0);
        pct(a)
            .partial_cmp(&pct(b))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.requests.cmp(&a.requests))
    });
    Ok(out)
}

fn summarize<Tz: TimeZone>(
    db: &Database,
    tz: &Tz,
    freq: DigestFrequency,
    key: &str,
    first: NaiveDate,
    next: NaiveDate,
) -> Result<DigestSummary, AppError> {
    let start = local_midnight_ts(tz, first);
    let end = local_midnight_ts(tz, next) - 1;
    let summary = db.get_usage_summary(Some(start), Some(end), None, None, None)?;
    let top_model = db
        .get_model_stats(Some(start), Some(end), None, None, None)?
        .into_iter()
        .max_by(|a, b| {
            let cost = |s: &str| s.parse::<f64>().unwrap_or(0.0);
            cost(&a.total_cost)
                .partial_cmp(&cost(&b.total_cost))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.request_count.cmp(&b.request_count))
        })
        .map(|m| m.model)
        .unwrap_or_default();
    let anomalies: i64 = {
        let conn = lock_conn!(db.conn);
        conn.query_row(
            "SELECT COUNT(*) FROM activity_events
              WHERE kind = ?1 AND created_at >= ?2 AND created_at <= ?3",
            rusqlite::params![
                ActivityKind::UsageAnomaly.as_str(),
                start * 1000,
                end * 1000 + 999
            ],
            |r| r.get(0),
        )?
    };
    let cost: f64 = summary.total_cost.parse().unwrap_or(0.0);
    Ok(DigestSummary {
        frequency: freq,
        period: key.to_string(),
        total_cost_usd: format!("{cost:.2}"),
        request_count: summary.total_requests,
        top_model,
        anomalies: anomalies.max(0) as u64,
        uptime: uptime_digest(db, tz, first, next)?,
    })
}

/// Send the digest when due. Returns the summary that was recorded.
pub fn run_if_due<Tz: TimeZone>(
    db: &Database,
    now: DateTime<Tz>,
) -> Result<Option<DigestSummary>, AppError> {
    let quiet = crate::settings::get_settings().notification_quiet_hours;
    run_with(db, &now, quiet.as_ref())
}

pub(crate) fn run_with<Tz: TimeZone>(
    db: &Database,
    now: &DateTime<Tz>,
    quiet: Option<&QuietHours>,
) -> Result<Option<DigestSummary>, AppError> {
    let settings = get_settings(db);
    if !settings.enabled || now.hour() < u32::from(settings.hour) {
        return Ok(None);
    }
    let (key, first, next) = period_for(settings.frequency, now);
    let last: Option<String> = db.get_setting(LAST_SENT_KEY)?;
    if last.as_deref() == Some(key.as_str()) {
        return Ok(None);
    }
    if crate::services::activity::in_quiet_hours(quiet, now.naive_local().time()) {
        return Ok(None);
    }
    let summary = summarize(db, &now.timezone(), settings.frequency, &key, first, next)?;
    db.set_setting(LAST_SENT_KEY, &key)?;
    crate::services::activity::record(
        db,
        ActivityKind::UsageDigest,
        None,
        serde_json::to_value(&summary).unwrap_or_default(),
    );
    Ok(Some(summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(y, m, d, h, 15, 0)
            .earliest()
            .unwrap()
    }

    fn insert(db: &Database, id: &str, model: &str, cost: &str, ts: i64) {
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    total_cost_usd, latency_ms, status_code, created_at)
                 VALUES (?1, 'p', 'claude', ?2, ?3, 1, 200, ?4)",
                rusqlite::params![id, model, cost, ts],
            )
            .unwrap();
    }

    fn enable(db: &Database, frequency: DigestFrequency) {
        save_settings(
            db,
            &DigestSettings {
                enabled: true,
                frequency,
                hour: 9,
            },
        )
        .unwrap();
    }

    #[test]
    fn daily_digest_summarises_yesterday_once() {
        let db = Database::memory().unwrap();
        enable(&db, DigestFrequency::Daily);
        let yesterday_noon = at(2026, 11, 9, 12).timestamp();
        insert(&db, "a", "cheap", "0.5", yesterday_noon);
        insert(&db, "b", "pricey", "2.0", yesterday_noon + 60);
        insert(&db, "c", "today", "9.0", at(2026, 11, 10, 8).timestamp());

        // Not before the configured hour.
        assert!(run_with(&db, &at(2026, 11, 10, 8), None).unwrap().is_none());
        let s = run_with(&db, &at(2026, 11, 10, 9), None).unwrap().unwrap();
        assert_eq!(s.period, "2026-11-09");
        assert_eq!(s.total_cost_usd, "2.50");
        assert_eq!(s.request_count, 2);
        assert_eq!(s.top_model, "pricey");
        // Only once per period.
        assert!(run_with(&db, &at(2026, 11, 10, 18), None)
            .unwrap()
            .is_none());
        let events = db.list_activity(10).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "usage_digest");
        assert_eq!(events[0].payload["topModel"], "pricey");
    }

    #[test]
    fn digest_lists_provider_uptime_with_30_day_history() {
        let db = Database::memory().unwrap();
        enable(&db, DigestFrequency::Daily);
        let yesterday = at(2026, 11, 9, 12).timestamp();
        insert(&db, "a", "m", "0.1", yesterday);
        insert(&db, "b", "m", "0.1", yesterday + 60);
        insert(&db, "c", "m", "0.1", at(2026, 11, 1, 12).timestamp());
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    latency_ms, status_code, created_at)
                 VALUES ('fail', 'p', 'claude', 'm', 1, 502, ?1)",
                [yesterday + 120],
            )
            .unwrap();
        db.rebuild_provider_uptime(None).unwrap();
        let s = run_with(&db, &at(2026, 11, 10, 9), None).unwrap().unwrap();
        assert_eq!(s.uptime.len(), 1);
        let u = &s.uptime[0];
        assert_eq!((u.app.as_str(), u.provider_id.as_str()), ("claude", "p"));
        assert_eq!(u.uptime_pct, "66.7");
        assert_eq!(u.requests, 3);
        assert_eq!(u.days.len(), UPTIME_DAYS as usize);
        assert_eq!(u.days.last().unwrap().date, "2026-11-09");
        assert!((u.days.last().unwrap().pct.unwrap() - 66.666).abs() < 0.01);
        let nov1 = u.days.iter().find(|d| d.date == "2026-11-01").unwrap();
        assert_eq!(nov1.pct, Some(100.0));
        assert_eq!(u.days[0].pct, None);
        let events = db.list_activity(10).unwrap();
        assert_eq!(events[0].payload["uptime"][0]["uptimePct"], "66.7");
    }

    #[test]
    fn digest_waits_for_quiet_hours_to_end() {
        let db = Database::memory().unwrap();
        enable(&db, DigestFrequency::Daily);
        let quiet = QuietHours {
            enabled: true,
            start_hour: 8,
            end_hour: 12,
        };
        assert!(run_with(&db, &at(2026, 11, 10, 10), Some(&quiet))
            .unwrap()
            .is_none());
        assert!(db.list_activity(10).unwrap().is_empty());
        assert!(run_with(&db, &at(2026, 11, 10, 12), Some(&quiet))
            .unwrap()
            .is_some());
    }

    #[test]
    fn weekly_digest_covers_last_monday_to_sunday() {
        let db = Database::memory().unwrap();
        enable(&db, DigestFrequency::Weekly);
        insert(&db, "in", "m", "1.0", at(2026, 11, 2, 10).timestamp()); // Monday
        insert(&db, "in2", "m", "1.0", at(2026, 11, 8, 23).timestamp()); // Sunday
        insert(&db, "out", "m", "5.0", at(2026, 11, 9, 10).timestamp()); // this Monday
        let s = run_with(&db, &at(2026, 11, 11, 10), None).unwrap().unwrap();
        assert_eq!(s.period, "2026-W45");
        assert_eq!(s.total_cost_usd, "2.00");
        assert!(run_with(&db, &at(2026, 11, 12, 10), None)
            .unwrap()
            .is_none());
    }

    #[test]
    fn disabled_digest_never_runs() {
        let db = Database::memory().unwrap();
        assert!(run_with(&db, &at(2026, 11, 10, 12), None)
            .unwrap()
            .is_none());
    }

    #[test]
    fn os_notification_for_the_digest_follows_the_per_kind_setting() {
        use crate::services::activity::wants_os_notification;
        let only_digest = vec!["usage_digest".to_string()];
        assert!(wants_os_notification(
            Some(&only_digest),
            ActivityKind::UsageDigest
        ));
        assert!(!wants_os_notification(Some(&[]), ActivityKind::UsageDigest));
        assert!(!wants_os_notification(None, ActivityKind::UsageDigest));
    }
}

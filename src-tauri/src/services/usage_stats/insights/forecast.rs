//! Month-end spend forecast (USE-F3).
//!
//! The projection uses the trailing 7-day run rate, adjusted for weekdays:
//! each weekday gets a weight (its average spend over the last 28 days divided
//! by the overall daily average), the trailing window is normalised by those
//! weights, and the rest of the month is projected with them. With under two
//! weeks of history all weights are 1 (plain average).

use super::{detail_clause, param_refs, rollup_clause, UsageScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone, Timelike};
use serde::Serialize;
use std::collections::BTreeMap;

/// Days used for the run rate.
const RUN_RATE_DAYS: i64 = 7;
/// Days used to learn the weekday pattern.
const WEEKDAY_HISTORY_DAYS: i64 = 28;
/// Minimum history before weekday weights are trusted.
const MIN_WEEKDAY_HISTORY_DAYS: i64 = 14;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MonthForecast {
    /// `YYYY-MM` (local time)
    pub month: String,
    pub month_to_date_usd: String,
    /// Month-to-date plus the projection for the rest of the month
    pub forecast_usd: String,
    /// Weekday-neutral daily run rate the projection is based on
    pub daily_run_rate_usd: String,
    pub days_in_month: u32,
    /// Full days of history behind the run rate (0 = extrapolated from today)
    pub basis_days: u32,
    pub weekday_adjusted: bool,
}

/// Inputs and result of the forecast, in nano-dollars (pure, unit-tested).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ForecastNumbers {
    pub mtd: i64,
    pub forecast: i64,
    pub run_rate: i64,
    pub basis_days: u32,
    pub weekday_adjusted: bool,
}

fn weekday_index(d: NaiveDate) -> usize {
    d.weekday().num_days_from_monday() as usize
}

/// Project spend for the month that contains `today`.
///
/// `daily` holds spend per local day (missing days count as 0 once data
/// exists); `day_fraction` is how much of today has elapsed (0..=1).
pub(crate) fn forecast_month(
    today: NaiveDate,
    day_fraction: f64,
    daily: &BTreeMap<NaiveDate, i64>,
) -> ForecastNumbers {
    let month_start = today.with_day(1).unwrap_or(today);
    let next_month = if today.month() == 12 {
        NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)
    }
    .unwrap_or(today + Duration::days(31));
    let month_end = next_month - Duration::days(1);

    let spend = |d: NaiveDate| daily.get(&d).copied().unwrap_or(0);
    let mtd: i64 = daily.range(month_start..=today).map(|(_, v)| *v).sum();

    // History starts at the first day with any spend: earlier days are "no
    // data yet", not zero-spend days.
    let first_data_day = daily.iter().find(|(_, v)| **v > 0).map(|(d, _)| *d);
    let yesterday = today - Duration::days(1);
    let history_start = |days: i64| {
        let from = today - Duration::days(days);
        first_data_day.map(|f| from.max(f))
    };

    // Weekday weights from the last 28 full days
    let mut weights = [1.0_f64; 7];
    let mut weekday_adjusted = false;
    if let Some(from) = history_start(WEEKDAY_HISTORY_DAYS) {
        let days: Vec<NaiveDate> = from.iter_days().take_while(|d| *d <= yesterday).collect();
        if days.len() as i64 >= MIN_WEEKDAY_HISTORY_DAYS {
            let total: f64 = days.iter().map(|d| spend(*d) as f64).sum();
            let mean = total / days.len() as f64;
            if mean > 0.0 {
                let mut sums = [0.0_f64; 7];
                let mut counts = [0_u32; 7];
                for d in &days {
                    sums[weekday_index(*d)] += spend(*d) as f64;
                    counts[weekday_index(*d)] += 1;
                }
                for i in 0..7 {
                    if counts[i] > 0 {
                        weights[i] = (sums[i] / counts[i] as f64) / mean;
                    }
                }
                weekday_adjusted = true;
            }
        }
    }
    let w = |d: NaiveDate| weights[weekday_index(d)];

    // Weekday-neutral run rate over the trailing full days
    let (run_rate, basis_days) = match history_start(RUN_RATE_DAYS) {
        Some(from) if from <= yesterday => {
            let days: Vec<NaiveDate> = from.iter_days().take_while(|d| *d <= yesterday).collect();
            let spent: f64 = days.iter().map(|d| spend(*d) as f64).sum();
            let weight: f64 = days.iter().map(|d| w(*d)).sum();
            let rate = if weight > 0.0 { spent / weight } else { 0.0 };
            (rate, days.len() as u32)
        }
        _ => {
            // No full day yet: extrapolate today's spend (at least 1 h elapsed)
            let fraction = day_fraction.clamp(1.0 / 24.0, 1.0);
            let rate = spend(today) as f64 / fraction / w(today).max(f64::EPSILON);
            (rate, 0)
        }
    };

    let mut remaining_weight = w(today) * (1.0 - day_fraction.clamp(0.0, 1.0));
    let mut d = today + Duration::days(1);
    while d <= month_end {
        remaining_weight += w(d);
        d += Duration::days(1);
    }
    let projected = (run_rate * remaining_weight).round() as i64;

    ForecastNumbers {
        mtd,
        forecast: mtd + projected.max(0),
        run_rate: run_rate.round() as i64,
        basis_days,
        weekday_adjusted,
    }
}

/// Spend per local day (nano-dollars) from detail rows and rollups.
pub(crate) fn daily_cost_nanos(
    conn: &rusqlite::Connection,
    scope: &UsageScope,
) -> Result<BTreeMap<NaiveDate, i64>, AppError> {
    let mut out: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let d = detail_clause(scope, false);
    let sql = format!(
        "SELECT date(l.created_at, 'unixepoch', 'localtime'), COALESCE(SUM(l.total_cost_nanos), 0)
         FROM proxy_request_logs l {} {} GROUP BY 1",
        d.join, d.where_clause
    );
    collect_days(conn, &sql, &d.params, &mut out)?;
    let r = rollup_clause(scope)?;
    let sql = format!(
        "SELECT r.date, COALESCE(SUM(r.total_cost_nanos), 0)
         FROM usage_daily_rollups r {} {} GROUP BY r.date",
        r.join, r.where_clause
    );
    collect_days(conn, &sql, &r.params, &mut out)?;
    Ok(out)
}

fn collect_days(
    conn: &rusqlite::Connection,
    sql: &str,
    params: &super::SqlParams,
    out: &mut BTreeMap<NaiveDate, i64>,
) -> Result<(), AppError> {
    let mut stmt = conn.prepare(sql)?;
    let refs = param_refs(params);
    let rows = stmt.query_map(refs.as_slice(), |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (day, nanos) = row?;
        if let Some(day) = day.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok()) {
            *out.entry(day).or_insert(0) += nanos;
        }
    }
    Ok(())
}

fn local_midnight_ts(day: NaiveDate) -> i64 {
    day.and_hms_opt(0, 0, 0)
        .and_then(|n| Local.from_local_datetime(&n).earliest())
        .map(|dt| dt.timestamp())
        .unwrap_or(0)
}

impl Database {
    /// Month-to-date spend and month-end projection (USE-F3). The scope's
    /// app / provider / model filters apply; its dates are ignored.
    pub fn get_month_forecast(&self, scope: &UsageScope) -> Result<MonthForecast, AppError> {
        let now = Local::now();
        let today = now.date_naive();
        let month_start = today.with_day(1).unwrap_or(today);
        let from = month_start.min(today - Duration::days(WEEKDAY_HISTORY_DAYS));
        let scope = UsageScope {
            start_date: Some(local_midnight_ts(from)),
            end_date: Some(now.timestamp()),
            ..scope.clone()
        };
        let daily = {
            let conn = lock_conn!(self.conn);
            daily_cost_nanos(&conn, &scope)?
        };
        let day_fraction = now.num_seconds_from_midnight() as f64 / 86_400.0;
        let n = forecast_month(today, day_fraction, &daily);
        let usd = |nanos: i64| format!("{:.6}", nanos as f64 / 1e9);
        let days_in_month = {
            let next = if today.month() == 12 {
                NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)
            };
            next.map(|n| (n - month_start).num_days() as u32)
                .unwrap_or(30)
        };
        Ok(MonthForecast {
            month: today.format("%Y-%m").to_string(),
            month_to_date_usd: usd(n.mtd),
            forecast_usd: usd(n.forecast),
            daily_run_rate_usd: usd(n.run_rate),
            days_in_month,
            basis_days: n.basis_days,
            weekday_adjusted: n.weekday_adjusted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USD: i64 = 1_000_000_000;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn flat_spend_projects_linearly() {
        // $10/day every day of November, today = Nov 15 at midnight (nothing spent yet)
        let today = day(2026, 11, 15);
        let daily: BTreeMap<_, _> = (1..15).map(|d| (day(2026, 11, d), 10 * USD)).collect();
        let n = forecast_month(today, 0.0, &daily);
        assert_eq!(n.mtd, 140 * USD);
        assert_eq!(n.run_rate, 10 * USD);
        assert_eq!(n.basis_days, 7);
        // 14 days spent + 16 remaining (Nov has 30 days) at $10
        assert_eq!(n.forecast, 300 * USD);
    }

    #[test]
    fn weekday_pattern_is_learned_and_applied() {
        // Weekdays $10, weekends $0 for four weeks before Mon 2026-11-30
        let today = day(2026, 11, 30); // a Monday
        assert_eq!(today.weekday(), chrono::Weekday::Mon);
        let mut daily = BTreeMap::new();
        let mut d = day(2026, 11, 2);
        while d < today {
            let weekend = matches!(d.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
            daily.insert(d, if weekend { 0 } else { 10 * USD });
            d += Duration::days(1);
        }
        let n = forecast_month(today, 0.0, &daily);
        assert!(n.weekday_adjusted);
        // Only today (a Monday) remains: projected at the weekday level, $10
        assert_eq!(n.forecast - n.mtd, 10 * USD);

        // A plain 7-day average would have said 50/7 ≈ $7.14 for Monday
        let plain = 50.0 / 7.0;
        assert!((((n.forecast - n.mtd) as f64 / USD as f64) - plain).abs() > 2.0);
    }

    #[test]
    fn short_history_uses_only_days_with_data() {
        // Usage started 3 days ago at $6/day: the run rate must not be diluted
        // by the four empty days before it.
        let today = day(2026, 12, 10);
        let daily: BTreeMap<_, _> = (7..10).map(|d| (day(2026, 12, d), 6 * USD)).collect();
        let n = forecast_month(today, 0.5, &daily);
        assert!(!n.weekday_adjusted);
        assert_eq!(n.basis_days, 3);
        assert_eq!(n.run_rate, 6 * USD);
        // 18 spent + half of today + 21 more days of December
        assert_eq!(n.forecast, 18 * USD + 3 * USD + 21 * 6 * USD);
    }

    #[test]
    fn first_day_extrapolates_today() {
        let today = day(2026, 12, 1);
        let daily: BTreeMap<_, _> = [(today, 2 * USD)].into_iter().collect();
        // A quarter of the day passed: $8/day pace
        let n = forecast_month(today, 0.25, &daily);
        assert_eq!(n.basis_days, 0);
        assert_eq!(n.run_rate, 8 * USD);
        assert_eq!(n.forecast, 2 * USD + 6 * USD + 30 * 8 * USD);
    }

    #[test]
    fn no_data_forecasts_zero() {
        let n = forecast_month(day(2026, 2, 10), 0.3, &BTreeMap::new());
        assert_eq!(n.mtd, 0);
        assert_eq!(n.forecast, 0);
    }

    #[test]
    fn previous_month_spend_counts_for_the_rate_but_not_mtd() {
        let today = day(2026, 12, 2);
        let mut daily = BTreeMap::new();
        for d in 20..=30 {
            daily.insert(day(2026, 11, d), 5 * USD);
        }
        daily.insert(day(2026, 12, 1), 5 * USD);
        let n = forecast_month(today, 0.0, &daily);
        assert_eq!(n.mtd, 5 * USD);
        assert_eq!(n.run_rate, 5 * USD);
        assert_eq!(n.forecast, 31 * 5 * USD);
    }

    #[test]
    fn database_forecast_reads_detail_and_rollups() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            let now = Local::now();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    total_cost_usd, latency_ms, status_code, created_at)
                 VALUES ('a', 'p', 'claude', 'm', '1.25', 1, 200, ?1)",
                [now.timestamp()],
            )
            .unwrap();
        }
        let f = db.get_month_forecast(&UsageScope::default()).unwrap();
        assert_eq!(f.month_to_date_usd, "1.250000");
        assert!(f.forecast_usd.parse::<f64>().unwrap() >= 1.25);
        let other_app = db
            .get_month_forecast(&UsageScope {
                app_type: Some("codex".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(other_app.month_to_date_usd, "0.000000");
    }
}

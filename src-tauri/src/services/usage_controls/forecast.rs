//! Month-end cost forecast (CO-02).
//!
//! Two projections from the daily cost series (detail rows + daily rollups):
//!
//! * linear: month-to-date spend ÷ elapsed days × days in month;
//! * weekday-weighted: month-to-date spend plus, for every remaining day, the
//!   average spend of that weekday over the trailing [`HISTORY_DAYS`] days
//!   (the overall daily average when a weekday has no history).
//!
//! The forecast is hidden (`None`) until the month has [`MIN_DAYS_WITH_DATA`]
//! days with usage.

use super::budget::{list_budgets, next_month_first, BudgetPeriod, BudgetScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::usage_stats::{effective_usage_log_filter, folded_app_type_sql};
use chrono::{Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MIN_DAYS_WITH_DATA: usize = 3;
pub const HISTORY_DAYS: i64 = 56;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostForecast {
    pub spent_usd: f64,
    pub linear_usd: f64,
    pub weighted_usd: f64,
    pub days_with_data: u32,
    pub day_of_month: u32,
    pub days_in_month: u32,
    /// Amount of the first enabled global monthly budget, for comparison.
    pub budget_usd: Option<f64>,
}

/// Pure forecast from a per-day cost series (days without usage may be
/// missing). `history` should cover at least the current month up to `today`.
pub fn forecast(history: &BTreeMap<NaiveDate, f64>, today: NaiveDate) -> Option<CostForecast> {
    let month_first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1)?;
    let next_first = next_month_first(month_first);
    let days_in_month = (next_first - month_first).num_days() as u32;
    let day_of_month = today.day();

    let month: Vec<(NaiveDate, f64)> = history
        .range(month_first..=today)
        .map(|(d, c)| (*d, *c))
        .collect();
    let days_with_data = month.len();
    if days_with_data < MIN_DAYS_WITH_DATA {
        return None;
    }
    let spent: f64 = month.iter().map(|(_, c)| c).sum();
    let daily_avg = spent / day_of_month as f64;
    let remaining_days = days_in_month - day_of_month;
    let linear = spent + daily_avg * remaining_days as f64;

    // Weekday averages over the trailing window (days without data count as 0).
    let window_start = today - Duration::days(HISTORY_DAYS - 1);
    let mut sums = [0.0f64; 7];
    let mut counts = [0u32; 7];
    let mut day = window_start;
    while day <= today {
        let wd = day.weekday().num_days_from_monday() as usize;
        sums[wd] += history.get(&day).copied().unwrap_or(0.0);
        counts[wd] += 1;
        day = day.succ_opt()?;
    }
    // Only trust weekday averages once the history reaches back before this month.
    let has_history = history
        .keys()
        .next()
        .is_some_and(|first| *first < month_first && *first >= window_start);
    let mut weighted = spent;
    let mut day = today.succ_opt()?;
    while day < next_first {
        let wd = day.weekday().num_days_from_monday() as usize;
        weighted += if has_history && counts[wd] > 0 {
            sums[wd] / counts[wd] as f64
        } else {
            daily_avg
        };
        day = day.succ_opt()?;
    }

    Some(CostForecast {
        spent_usd: spent,
        linear_usd: linear,
        weighted_usd: weighted,
        days_with_data: days_with_data as u32,
        day_of_month,
        days_in_month,
        budget_usd: None,
    })
}

/// Daily cost (local dates) from `first_day` on, detail rows and rollups.
pub(crate) fn daily_costs(
    db: &Database,
    first_day: NaiveDate,
    app_type: Option<&str>,
) -> Result<BTreeMap<NaiveDate, f64>, AppError> {
    let start_ts = super::local_midnight_ts(&Local, first_day);
    let first = first_day.format("%Y-%m-%d").to_string();
    let (detail_app, rollup_app) = match app_type {
        Some(_) => (
            format!(" AND {} = ?3", folded_app_type_sql("l.app_type")),
            format!(" AND {} = ?3", folded_app_type_sql("r.app_type")),
        ),
        None => (String::new(), String::new()),
    };
    let sql = format!(
        "SELECT date(l.created_at, 'unixepoch', 'localtime') AS d,
                SUM(CAST(l.total_cost_usd AS REAL))
           FROM proxy_request_logs l
          WHERE {eff} AND l.created_at >= ?1{detail_app}
          GROUP BY d
         UNION ALL
         SELECT r.date, SUM(CAST(r.total_cost_usd AS REAL))
           FROM usage_daily_rollups r
          WHERE r.date >= ?2{rollup_app}
          GROUP BY r.date",
        eff = effective_usage_log_filter("l"),
    );
    let conn = lock_conn!(db.conn);
    let mut stmt = conn.prepare(&sql)?;
    let map_row =
        |row: &rusqlite::Row<'_>| Ok((row.get::<_, String>(0)?, row.get::<_, Option<f64>>(1)?));
    let rows: Vec<(String, Option<f64>)> = match app_type {
        Some(app) => stmt
            .query_map(rusqlite::params![start_ts, first, app], map_row)?
            .collect::<Result<_, _>>()?,
        None => stmt
            .query_map(rusqlite::params![start_ts, first], map_row)?
            .collect::<Result<_, _>>()?,
    };
    let mut out = BTreeMap::new();
    for (date, cost) in rows {
        if let Ok(day) = NaiveDate::parse_from_str(&date, "%Y-%m-%d") {
            *out.entry(day).or_insert(0.0) += cost.unwrap_or(0.0);
        }
    }
    Ok(out)
}

/// Forecast for the current month (optionally one app) with the global
/// monthly budget for comparison.
pub fn current_month(
    db: &Database,
    app_type: Option<&str>,
) -> Result<Option<CostForecast>, AppError> {
    let today = Local::now().date_naive();
    let history = daily_costs(db, today - Duration::days(HISTORY_DAYS - 1), app_type)?;
    let budget = list_budgets(db)
        .into_iter()
        .find(|b| b.enabled && b.scope == BudgetScope::Global && b.period == BudgetPeriod::Monthly)
        .map(|b| b.amount_usd);
    Ok(forecast(&history, today).map(|f| CostForecast {
        budget_usd: budget,
        ..f
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn hidden_with_fewer_than_three_days_of_data() {
        let mut h = BTreeMap::new();
        h.insert(d(2026, 11, 1), 5.0);
        h.insert(d(2026, 11, 2), 5.0);
        // Data from last month does not count towards this month's days.
        h.insert(d(2026, 10, 31), 5.0);
        assert!(forecast(&h, d(2026, 11, 10)).is_none());
        h.insert(d(2026, 11, 3), 5.0);
        assert!(forecast(&h, d(2026, 11, 10)).is_some());
    }

    #[test]
    fn linear_projection_scales_month_to_date() {
        // November has 30 days; $2/day for 10 days -> $60 projected.
        let h: BTreeMap<_, _> = (1..=10).map(|day| (d(2026, 11, day), 2.0)).collect();
        let f = forecast(&h, d(2026, 11, 10)).unwrap();
        assert!((f.spent_usd - 20.0).abs() < 1e-9);
        assert!((f.linear_usd - 60.0).abs() < 1e-9);
        // No history before the month: weighted falls back to the daily average.
        assert!((f.weighted_usd - 60.0).abs() < 1e-9);
        assert_eq!(
            (f.day_of_month, f.days_in_month, f.days_with_data),
            (10, 30, 10)
        );
    }

    #[test]
    fn weekday_weighting_follows_the_weekly_pattern() {
        // Eight weeks of history: weekdays cost $10, weekends nothing.
        let today = d(2026, 11, 11); // a Wednesday
        let mut h = BTreeMap::new();
        let mut day = today - Duration::days(HISTORY_DAYS - 1);
        while day <= today {
            if day.weekday().num_days_from_monday() < 5 {
                h.insert(day, 10.0);
            }
            day = day.succ_opt().unwrap();
        }
        let f = forecast(&h, today).unwrap();
        // Nov 1-11: weekdays are 2-6 and 9-11 -> 8 × $10.
        assert!((f.spent_usd - 80.0).abs() < 1e-9);
        // Remaining Nov 12-30: weekdays 12,13,16-20,23-27,30 -> 13 × $10.
        assert!((f.weighted_usd - 210.0).abs() < 1e-9, "{}", f.weighted_usd);
        // Linear ignores the pattern: 80 / 11 × 30.
        assert!((f.linear_usd - 80.0 / 11.0 * 30.0).abs() < 1e-9);
    }

    #[test]
    fn current_month_reads_rollups_and_logs() {
        let db = Database::memory().unwrap();
        let today = Local::now().date_naive();
        {
            let conn = db.conn.lock().unwrap();
            for back in 0..3 {
                let day = today - Duration::days(back);
                conn.execute(
                    "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count, total_cost_usd)
                     VALUES (?1, 'claude', 'p', 'm', 1, '1.5')",
                    [day.format("%Y-%m-%d").to_string()],
                )
                .unwrap();
            }
        }
        let history = daily_costs(&db, today - Duration::days(5), None).unwrap();
        assert_eq!(history.len(), 3);
        assert!((history.values().sum::<f64>() - 4.5).abs() < 1e-9);
        assert!(daily_costs(&db, today - Duration::days(5), Some("codex"))
            .unwrap()
            .is_empty());
        // Whether the forecast shows depends on how many of those days fall in this month.
        let f = current_month(&db, None).unwrap();
        assert_eq!(f.is_some(), today.day() >= 3);
    }
}

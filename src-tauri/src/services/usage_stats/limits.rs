//! Provider spending limits (daily / monthly).

use crate::services::usage_stats::*;

impl Database {
    /// 检查 Provider 使用限额
    pub fn check_provider_limits(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<ProviderLimitStatus, AppError> {
        let conn = self.read_conn()?;

        // 获取 provider 的限额设置
        let (limit_daily, limit_monthly) = conn
            .query_row(
                "SELECT meta FROM providers WHERE id = ? AND app_type = ?",
                params![provider_id, app_type],
                |row| {
                    let meta_str: String = row.get(0)?;
                    Ok(meta_str)
                },
            )
            .ok()
            .and_then(|meta_str| serde_json::from_str::<serde_json::Value>(&meta_str).ok())
            .map(|meta| {
                let daily = meta
                    .get("limitDailyUsd")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok());
                let monthly = meta
                    .get("limitMonthlyUsd")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok());
                (daily, monthly)
            })
            .unwrap_or((None, None));

        // 今日 / 本月用量（明细 + rollup）。边界在 Rust 侧按本地时区算好，
        // 让 created_at / date 比较能走索引（CCS-515）。
        let today = Local::now().date_naive();
        let daily_usage =
            provider_cost_in_window(&conn, provider_id, app_type, &LocalWindow::day(today));
        let monthly_usage =
            provider_cost_in_window(&conn, provider_id, app_type, &LocalWindow::month(today));

        let daily_exceeded = limit_daily
            .map(|limit| daily_usage >= limit)
            .unwrap_or(false);
        let monthly_exceeded = limit_monthly
            .map(|limit| monthly_usage >= limit)
            .unwrap_or(false);

        Ok(ProviderLimitStatus {
            provider_id: provider_id.to_string(),
            daily_usage: format!("{daily_usage:.6}"),
            daily_limit: limit_daily.map(|l| format!("{l:.2}")),
            daily_exceeded,
            monthly_usage: format!("{monthly_usage:.6}"),
            monthly_limit: limit_monthly.map(|l| format!("{l:.2}")),
            monthly_exceeded,
        })
    }
}

/// Provider 限额状态
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderLimitStatus {
    pub provider_id: String,
    pub daily_usage: String,
    pub daily_limit: Option<String>,
    pub daily_exceeded: bool,
    pub monthly_usage: String,
    pub monthly_limit: Option<String>,
    pub monthly_exceeded: bool,
}

/// Detail-log + rollup cost for one provider inside `[start, end)` (CCS-515).
///
/// Bounds are computed in Rust so `created_at` / `date` comparisons can use
/// `idx_request_logs_provider_created` and the rollup primary key; wrapping
/// the columns in `date(datetime(...))` forced a scan of every row.
pub(crate) const PROVIDER_COST_IN_RANGE_SQL: &str = "SELECT COALESCE(SUM(cost), 0) FROM (
        SELECT CAST(total_cost_usd AS REAL) as cost
        FROM proxy_request_logs
        WHERE provider_id = ?1 AND app_type = ?2
          AND created_at >= ?3 AND created_at < ?4
        UNION ALL
        SELECT CAST(total_cost_usd AS REAL)
        FROM usage_daily_rollups
        WHERE provider_id = ?1 AND app_type = ?2
          AND date >= ?5 AND date < ?6
        UNION ALL
        SELECT CAST(total_cost_usd AS REAL)
        FROM usage_daily_shadow_rollups
        WHERE provider_id = ?1 AND app_type = ?2
          AND date >= ?5 AND date < ?6
    )";

/// Local-time window used for provider limits: `[start, end)` as unix seconds
/// plus the matching `[start_day, end_day)` rollup date strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalWindow {
    pub start_ts: i64,
    pub end_ts: i64,
    pub start_day: String,
    pub end_day: String,
}

impl LocalWindow {
    fn between(start: NaiveDate, end: NaiveDate) -> Self {
        Self {
            start_ts: local_midnight_timestamp(start),
            end_ts: local_midnight_timestamp(end),
            start_day: start.format("%Y-%m-%d").to_string(),
            end_day: end.format("%Y-%m-%d").to_string(),
        }
    }

    /// The local calendar day containing `today`.
    pub(crate) fn day(today: NaiveDate) -> Self {
        Self::between(today, today.succ_opt().unwrap_or(today))
    }

    /// The local calendar month containing `today`.
    pub(crate) fn month(today: NaiveDate) -> Self {
        let start = today.with_day(1).unwrap_or(today);
        let end = if start.month() == 12 {
            NaiveDate::from_ymd_opt(start.year() + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(start.year(), start.month() + 1, 1)
        }
        .unwrap_or(today);
        Self::between(start, end)
    }
}

/// Unix timestamp of local midnight at the start of `day` (the earliest
/// instant when DST makes midnight ambiguous, the next valid hour when it
/// does not exist).
fn local_midnight_timestamp(day: NaiveDate) -> i64 {
    for hour in 0..3 {
        if let Some(naive) = day.and_hms_opt(hour, 0, 0) {
            match Local.from_local_datetime(&naive) {
                chrono::LocalResult::Single(dt) => return dt.timestamp(),
                chrono::LocalResult::Ambiguous(earliest, _) => return earliest.timestamp(),
                chrono::LocalResult::None => continue,
            }
        }
    }
    day.and_hms_opt(0, 0, 0)
        .map(|naive| naive.and_utc().timestamp())
        .unwrap_or_default()
}

fn provider_cost_in_window(
    conn: &Connection,
    provider_id: &str,
    app_type: &str,
    window: &LocalWindow,
) -> f64 {
    conn.query_row(
        PROVIDER_COST_IN_RANGE_SQL,
        params![
            provider_id,
            app_type,
            window.start_ts,
            window.end_ts,
            window.start_day,
            window.end_day
        ],
        |row| row.get(0),
    )
    .unwrap_or(0.0)
}

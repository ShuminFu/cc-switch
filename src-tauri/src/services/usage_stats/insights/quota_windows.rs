//! Plan quota windows for the trend chart (USE-F7).
//!
//! Windows come from the subscription quota the app already fetched (the
//! in-memory `UsageCache` written by the subscription commands), so drawing
//! them never calls a vendor API. Each tier with a reset time and a known
//! length (5-hour, daily, weekly, monthly) becomes a band `[reset - length,
//! reset]`; weekly/daily/monthly tiers also get their previous cycles. The
//! spend recorded inside each band is summed from the usage tables.

use super::{detail_clause, param_refs, UsageScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::subscription::SubscriptionQuota;
use serde::Serialize;

/// Previous cycles drawn for periodic tiers.
const PREVIOUS_CYCLES: i64 = 4;

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub app_type: String,
    /// Tier id, e.g. `five_hour`, `seven_day`
    pub tier: String,
    pub start_ts: i64,
    pub end_ts: i64,
    /// The window containing "now" (has utilization); earlier cycles are history
    pub current: bool,
    /// 0–100, current window only
    pub utilization: Option<f64>,
    /// Spend recorded inside the window (up to now)
    pub spend_usd: String,
}

/// Length in seconds of a quota tier, from its name; None = unknown/irregular.
pub(crate) fn tier_length_secs(name: &str) -> Option<i64> {
    let n = name.to_ascii_lowercase();
    const HOUR: i64 = 3600;
    if n.contains("five_hour") || n.contains("5h") || n.contains("5_hour") {
        Some(5 * HOUR)
    } else if n.contains("seven_day") || n.contains("weekly") || n.contains("7d") {
        Some(7 * 24 * HOUR)
    } else if n.contains("daily") || n.contains("one_day") || n.contains("24h") {
        Some(24 * HOUR)
    } else if n.contains("monthly") || n.contains("30d") {
        Some(30 * 24 * HOUR)
    } else {
        None
    }
}

/// Bands for one app's quota snapshot (pure; spend filled in later).
pub(crate) fn windows_from_quota(app: &str, quota: &SubscriptionQuota) -> Vec<QuotaWindow> {
    let mut out = Vec::new();
    if !quota.success {
        return out;
    }
    for tier in &quota.tiers {
        let Some(len) = tier_length_secs(&tier.name) else {
            continue;
        };
        let Some(reset) = tier
            .resets_at
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp())
        else {
            continue;
        };
        // A 5-hour session starts on first use, so earlier cycles are unknown
        let cycles = if len == 5 * 3600 { 0 } else { PREVIOUS_CYCLES };
        for k in 0..=cycles {
            let end = reset - k * len;
            out.push(QuotaWindow {
                app_type: app.to_string(),
                tier: tier.name.clone(),
                start_ts: end - len,
                end_ts: end,
                current: k == 0,
                utilization: (k == 0).then_some(tier.utilization),
                spend_usd: "0.000000".to_string(),
            });
        }
    }
    out
}

impl Database {
    /// Fill `spend_usd` for each window (detail rows; app-folded like the dashboard).
    pub(crate) fn fill_quota_window_spend(
        &self,
        windows: &mut [QuotaWindow],
        now: i64,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        for w in windows.iter_mut() {
            let scope = UsageScope {
                start_date: Some(w.start_ts),
                end_date: Some(w.end_ts.min(now)),
                app_type: Some(w.app_type.clone()),
                ..Default::default()
            };
            if w.start_ts > now {
                continue;
            }
            let d = detail_clause(&scope, false);
            let sql = format!(
                "SELECT COALESCE(SUM(l.total_cost_nanos), 0) FROM proxy_request_logs l {} {}",
                d.join, d.where_clause
            );
            let refs = param_refs(&d.params);
            let nanos: i64 = conn.query_row(&sql, refs.as_slice(), |r| r.get(0))?;
            w.spend_usd = super::nanos_to_usd_string(nanos);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::subscription::{CredentialStatus, QuotaTier};

    fn quota(tiers: Vec<(&str, f64, Option<&str>)>) -> SubscriptionQuota {
        SubscriptionQuota {
            tool: "claude".into(),
            credential_status: CredentialStatus::Valid,
            credential_message: None,
            success: true,
            tiers: tiers
                .into_iter()
                .map(|(name, utilization, resets)| QuotaTier {
                    name: name.into(),
                    utilization,
                    resets_at: resets.map(str::to_string),
                    used_value_usd: None,
                    max_value_usd: None,
                })
                .collect(),
            extra_usage: None,
            error: None,
            queried_at: None,
        }
    }

    #[test]
    fn tiers_become_bands_with_history_for_periodic_windows() {
        let q = quota(vec![
            ("five_hour", 42.0, Some("2026-12-01T15:00:00Z")),
            ("seven_day", 10.0, Some("2026-12-05T00:00:00Z")),
            ("mystery", 1.0, Some("2026-12-05T00:00:00Z")),
            ("seven_day_opus", 5.0, None),
        ]);
        let w = windows_from_quota("claude", &q);
        let five: Vec<_> = w.iter().filter(|x| x.tier == "five_hour").collect();
        assert_eq!(five.len(), 1);
        assert_eq!(five[0].end_ts - five[0].start_ts, 5 * 3600);
        assert_eq!(five[0].utilization, Some(42.0));
        let week: Vec<_> = w.iter().filter(|x| x.tier == "seven_day").collect();
        assert_eq!(week.len(), 1 + PREVIOUS_CYCLES as usize);
        assert!(week[0].current && !week[1].current);
        assert_eq!(week[1].end_ts, week[0].start_ts, "cycles are contiguous");
        assert_eq!(week[1].utilization, None);
        assert!(w
            .iter()
            .all(|x| x.tier != "mystery" && x.tier != "seven_day_opus"));
    }

    #[test]
    fn failed_quota_gives_no_bands() {
        let mut q = quota(vec![("five_hour", 1.0, Some("2026-12-01T15:00:00Z"))]);
        q.success = false;
        assert!(windows_from_quota("claude", &q).is_empty());
    }

    #[test]
    fn spend_is_summed_inside_each_window_for_the_app() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            for (id, app, ts, cost) in [
                ("in", "claude", 1_000, "1.5"),
                ("desktop", "claude-desktop", 1_500, "0.5"),
                ("out", "claude", 5_000, "9"),
                ("other", "codex", 1_200, "7"),
            ] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        total_cost_usd, latency_ms, status_code, created_at)
                     VALUES (?1, 'p', ?2, 'm', ?4, 1, 200, ?3)",
                    rusqlite::params![id, app, ts, cost],
                )
                .unwrap();
            }
        }
        let mut w = vec![QuotaWindow {
            app_type: "claude".into(),
            tier: "five_hour".into(),
            start_ts: 900,
            end_ts: 2_000,
            current: true,
            utilization: Some(1.0),
            spend_usd: String::new(),
        }];
        db.fill_quota_window_spend(&mut w, 10_000).unwrap();
        assert_eq!(w[0].spend_usd, "2.000000");
    }

    #[test]
    fn tier_lengths() {
        assert_eq!(tier_length_secs("five_hour"), Some(18_000));
        assert_eq!(tier_length_secs("seven_day_sonnet"), Some(604_800));
        assert_eq!(tier_length_secs("daily_requests"), Some(86_400));
        assert_eq!(tier_length_secs("gemini-2.5-pro"), None);
    }
}

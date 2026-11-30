//! Anomaly detection on spend, request rate and error rate (CO-09).
//!
//! For every app, the last 60 minutes are compared with the trailing 7-day
//! hourly baseline (168 buckets, hours without traffic count as zero):
//!
//! * spend / requests: anomalous when above mean + 3σ and above a small
//!   absolute floor ([`MIN_COST_USD`], [`MIN_REQUESTS`]) so idle baselines
//!   don't alert on a handful of requests;
//! * error rate: anomalous when at least [`MIN_ERROR_SAMPLE`] requests were
//!   made, the rate is at least [`MIN_ERROR_RATE`] and above mean + 3σ of the
//!   hourly error rates (hours with traffic only).
//!
//! An `usage_anomaly` activity event (with a link to the usage inspector) is
//! raised at most once per hour per app.

use super::{load_json, save_json};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::usage_stats::{effective_usage_log_filter, folded_app_type_sql};
use chrono::{DateTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const ANOMALY_KEY: &str = "usage_anomaly";
const STATE_KEY: &str = "usage_anomaly_state";
pub const BASELINE_HOURS: usize = 7 * 24;
pub const SIGMA: f64 = 3.0;
pub const MIN_REQUESTS: f64 = 20.0;
pub const MIN_COST_USD: f64 = 1.0;
pub const MIN_ERROR_SAMPLE: u64 = 10;
pub const MIN_ERROR_RATE: f64 = 0.2;
const ALERT_COOLDOWN_SECS: i64 = 3600;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnomalySettings {
    pub enabled: bool,
}

impl Default for AnomalySettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

pub fn get_settings(db: &Database) -> AnomalySettings {
    load_json(db, ANOMALY_KEY)
}

pub fn save_settings(db: &Database, s: &AnomalySettings) -> Result<(), AppError> {
    save_json(db, ANOMALY_KEY, s)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HourBucket {
    pub requests: u64,
    pub errors: u64,
    pub cost: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Spend,
    Requests,
    ErrorRate,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Anomaly {
    pub metric: Metric,
    pub value: f64,
    pub mean: f64,
    pub std_dev: f64,
}

fn mean_std(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    (mean, var.sqrt())
}

/// Compare `current` with the hourly `baseline`.
pub fn detect(baseline: &[HourBucket], current: &HourBucket) -> Vec<Anomaly> {
    let mut out = Vec::new();
    let mut check = |metric: Metric, series: Vec<f64>, value: f64, floor: f64| {
        let (mean, std_dev) = mean_std(&series);
        if value >= floor && value > mean + SIGMA * std_dev {
            out.push(Anomaly {
                metric,
                value,
                mean,
                std_dev,
            });
        }
    };
    check(
        Metric::Spend,
        baseline.iter().map(|b| b.cost).collect(),
        current.cost,
        MIN_COST_USD,
    );
    check(
        Metric::Requests,
        baseline.iter().map(|b| b.requests as f64).collect(),
        current.requests as f64,
        MIN_REQUESTS,
    );
    if current.requests >= MIN_ERROR_SAMPLE {
        let rate = current.errors as f64 / current.requests as f64;
        let rates: Vec<f64> = baseline
            .iter()
            .filter(|b| b.requests > 0)
            .map(|b| b.errors as f64 / b.requests as f64)
            .collect();
        check(Metric::ErrorRate, rates, rate, MIN_ERROR_RATE);
    }
    out
}

/// Per-app `(baseline buckets, current hour)` ending at `now_ts`.
fn load_series(
    db: &Database,
    now_ts: i64,
) -> Result<HashMap<String, (Vec<HourBucket>, HourBucket)>, AppError> {
    let current_start = now_ts - 3600;
    let base_start = current_start - BASELINE_HOURS as i64 * 3600;
    let sql = format!(
        "SELECT {app} AS a,
                CAST((l.created_at - ?1) / 3600 AS INTEGER) AS b,
                COUNT(*),
                SUM(CASE WHEN l.status_code >= 400 THEN 1 ELSE 0 END),
                COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0)
           FROM proxy_request_logs l
          WHERE {eff} AND l.created_at >= ?1 AND l.created_at <= ?2
          GROUP BY a, b",
        app = folded_app_type_sql("l.app_type"),
        eff = effective_usage_log_filter("l"),
    );
    let conn = lock_conn!(db.conn);
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params![base_start, now_ts], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out: HashMap<String, (Vec<HourBucket>, HourBucket)> = HashMap::new();
    for (app, bucket, n, errors, cost) in rows {
        let entry = out.entry(app).or_insert_with(|| {
            (
                vec![HourBucket::default(); BASELINE_HOURS],
                HourBucket::default(),
            )
        });
        let target = if bucket as usize >= BASELINE_HOURS {
            &mut entry.1
        } else {
            &mut entry.0[bucket.max(0) as usize]
        };
        target.requests += n.max(0) as u64;
        target.errors += errors.max(0) as u64;
        target.cost += cost;
    }
    Ok(out)
}

/// Detect anomalies for every app and record at most one event per hour per
/// app. Returns the apps that raised an event.
pub fn run<Tz: TimeZone>(db: &Database, now: DateTime<Tz>) -> Result<Vec<String>, AppError> {
    if !get_settings(db).enabled {
        return Ok(Vec::new());
    }
    let now_ts = now.timestamp();
    let mut last_alert: HashMap<String, i64> = load_json(db, STATE_KEY);
    let mut raised = Vec::new();
    for (app, (baseline, current)) in load_series(db, now_ts)? {
        let found = detect(&baseline, &current);
        if found.is_empty() {
            continue;
        }
        if last_alert
            .get(&app)
            .is_some_and(|t| now_ts - t < ALERT_COOLDOWN_SECS)
        {
            continue;
        }
        last_alert.insert(app.clone(), now_ts);
        let metric = found
            .iter()
            .map(|a| match a.metric {
                Metric::Spend => "spend",
                Metric::Requests => "requests",
                Metric::ErrorRate => "error_rate",
            })
            .collect::<Vec<_>>()
            .join(", ");
        crate::services::activity::record(
            db,
            crate::services::activity::ActivityKind::UsageAnomaly,
            Some(&app),
            serde_json::json!({
                "metric": metric,
                "details": found,
                "since": now_ts - 3600,
                "link": "usage",
                "appType": app,
            }),
        );
        raised.push(app);
    }
    save_json(db, STATE_KEY, &last_alert)?;
    Ok(raised)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic noisy baseline: 168 hours oscillating around `level`.
    fn baseline(level: f64, errors_per_hour: u64) -> Vec<HourBucket> {
        (0..BASELINE_HOURS)
            .map(|h| {
                let wiggle = ((h * 7919) % 11) as f64 / 10.0 - 0.5; // -0.5..0.5
                let requests = (level * (1.0 + wiggle * 0.4)).round().max(0.0) as u64;
                HourBucket {
                    requests,
                    errors: errors_per_hour.min(requests),
                    cost: requests as f64 * 0.05,
                }
            })
            .collect()
    }

    #[test]
    fn normal_traffic_is_not_anomalous() {
        let base = baseline(100.0, 2);
        for h in [0, 50, 100, 167] {
            assert!(detect(&base, &base[h]).is_empty(), "hour {h}");
        }
    }

    #[test]
    fn spend_and_request_spikes_are_detected() {
        let base = baseline(100.0, 2);
        let spike = HourBucket {
            requests: 600,
            errors: 6,
            cost: 30.0,
        };
        let metrics: Vec<Metric> = detect(&base, &spike).iter().map(|a| a.metric).collect();
        assert_eq!(metrics, vec![Metric::Spend, Metric::Requests]);
    }

    #[test]
    fn small_absolute_numbers_do_not_alert_on_an_idle_baseline() {
        let idle = vec![HourBucket::default(); BASELINE_HOURS];
        let few = HourBucket {
            requests: 5,
            errors: 0,
            cost: 0.2,
        };
        assert!(detect(&idle, &few).is_empty());
        // A runaway loop on an idle baseline still alerts.
        let runaway = HourBucket {
            requests: 400,
            errors: 0,
            cost: 12.0,
        };
        assert_eq!(detect(&idle, &runaway).len(), 2);
    }

    #[test]
    fn error_rate_spikes_are_detected() {
        let base = baseline(100.0, 2);
        let failing = HourBucket {
            requests: 100,
            errors: 60,
            cost: 5.0,
        };
        let found = detect(&base, &failing);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].metric, Metric::ErrorRate);
        assert!((found[0].value - 0.6).abs() < 1e-9);
        // Too few requests to judge an error rate.
        let tiny = HourBucket {
            requests: 4,
            errors: 4,
            cost: 0.1,
        };
        assert!(detect(&base, &tiny).is_empty());
    }

    fn insert_requests(db: &Database, app: &str, n: usize, ts: i64, status: u16) {
        let conn = db.conn.lock().unwrap();
        for i in 0..n {
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    total_cost_usd, latency_ms, status_code, created_at)
                 VALUES (?1, 'p', ?2, 'm', '0.05', 1, ?3, ?4)",
                rusqlite::params![format!("{app}-{ts}-{i}-{status}"), app, status, ts],
            )
            .unwrap();
        }
    }

    #[test]
    fn at_most_one_alert_per_hour_per_app() {
        let db = Database::memory().unwrap();
        let now = chrono::Local::now();
        let ts = now.timestamp();
        // A quiet day of history, then a burst in the last hour for claude only.
        for h in 2..26 {
            insert_requests(&db, "claude", 2, ts - h * 3600, 200);
        }
        insert_requests(&db, "claude", 300, ts - 600, 200);
        insert_requests(&db, "codex", 2, ts - 600, 200);

        assert_eq!(run(&db, now).unwrap(), vec!["claude".to_string()]);
        // Still anomalous 30 minutes later, but within the cooldown.
        assert!(run(&db, now + chrono::Duration::minutes(30))
            .unwrap()
            .is_empty());
        let events = db.list_activity(10).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "usage_anomaly");
        assert_eq!(events[0].payload["link"], "usage");
        assert_eq!(events[0].app.as_deref(), Some("claude"));

        // Disabled detection records nothing.
        save_settings(&db, &AnomalySettings { enabled: false }).unwrap();
        assert!(run(&db, now + chrono::Duration::hours(2))
            .unwrap()
            .is_empty());
    }
}

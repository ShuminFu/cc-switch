//! Usage export as CSV or JSON (CO-03).
//!
//! Two datasets, both produced by the same queries the dashboard uses so the
//! numbers match for the same filter:
//!
//! * `requests`: the filtered request log (`get_request_logs`). Columns, in
//!   order: [`REQUEST_COLUMNS`]. Covers retained detail rows only (older days
//!   exist as rollups, see CO-10).
//! * `daily`: the trend series (`get_daily_trends`: hourly buckets for ranges
//!   up to 24 h, daily otherwise, rollups included). Columns: [`DAILY_COLUMNS`].
//! * `savings` (OB-05): money saved by prompt caching and the response cache
//!   per provider and model (`get_cache_savings`). Columns: [`SAVINGS_COLUMNS`].
//!
//! Costs are USD strings with the stored precision; timestamps are RFC 3339 in
//! local time. CSV follows RFC 4180 (comma separated, CRLF, quoted when needed).

use crate::database::Database;
use crate::error::AppError;
use crate::services::usage_stats::{compute_rollup_date_bounds, LogFilters, RequestLogDetail};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportDataset {
    Requests,
    Daily,
    /// OB-05: prompt-cache and response-cache savings per provider / model.
    Savings,
}

/// Filter shared with the dashboard header (all optional).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFilter {
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub start_date: Option<i64>,
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub end_date: Option<i64>,
    #[cfg_attr(test, ts(optional))]
    pub app_type: Option<String>,
    #[cfg_attr(test, ts(optional))]
    pub provider_name: Option<String>,
    #[cfg_attr(test, ts(optional))]
    pub model: Option<String>,
}

pub const REQUEST_COLUMNS: [&str; 19] = [
    "request_id",
    "created_at",
    "app_type",
    "provider_id",
    "provider_name",
    "model",
    "request_model",
    "status_code",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "input_cost_usd",
    "output_cost_usd",
    "cache_read_cost_usd",
    "cache_creation_cost_usd",
    "total_cost_usd",
    "latency_ms",
    "data_source",
];

pub const DAILY_COLUMNS: [&str; 8] = [
    "period",
    "request_count",
    "input_tokens",
    "output_tokens",
    "cache_creation_tokens",
    "cache_read_tokens",
    "total_tokens",
    "total_cost_usd",
];

pub const SAVINGS_COLUMNS: [&str; 10] = [
    "provider_id",
    "provider_name",
    "app_type",
    "model",
    "cache_read_tokens",
    "prompt_cache_saved_usd",
    "response_cache_hits",
    "response_cache_saved_usd",
    "total_saved_usd",
    "priced",
];

/// Rollup days fully covered by `[start, end]` as `(first, last)` dates
/// (inclusive), the rule the dashboard summary uses.
pub(crate) fn full_rollup_days(
    start: Option<i64>,
    end: Option<i64>,
) -> (Option<String>, Option<String>) {
    match compute_rollup_date_bounds(start, end) {
        Ok(b) if b.is_empty => (Some("9999-12-31".into()), Some("0000-01-01".into())),
        Ok(b) => (b.start, b.end),
        Err(_) => (None, None),
    }
}

fn iso_local(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| ts.to_string())
}

fn request_row(log: &RequestLogDetail) -> Vec<Value> {
    vec![
        json!(log.request_id),
        json!(iso_local(log.created_at)),
        json!(log.app_type),
        json!(log.provider_id),
        json!(log.provider_name.clone().unwrap_or_default()),
        json!(log.model),
        json!(log.request_model.clone().unwrap_or_default()),
        json!(log.status_code),
        json!(log.input_tokens),
        json!(log.output_tokens),
        json!(log.cache_read_tokens),
        json!(log.cache_creation_tokens),
        json!(log.input_cost_usd),
        json!(log.output_cost_usd),
        json!(log.cache_read_cost_usd),
        json!(log.cache_creation_cost_usd),
        json!(log.total_cost_usd),
        json!(log.latency_ms),
        json!(log.data_source.clone().unwrap_or_else(|| "proxy".into())),
    ]
}

/// Rows of the dataset as `(columns, rows)`.
pub fn collect(
    db: &Database,
    dataset: ExportDataset,
    filter: &ExportFilter,
) -> Result<(Vec<&'static str>, Vec<Vec<Value>>), AppError> {
    match dataset {
        ExportDataset::Requests => {
            let filters = LogFilters {
                app_type: filter.app_type.clone(),
                provider_name: filter.provider_name.clone(),
                model: filter.model.clone(),
                status_code: None,
                start_date: filter.start_date,
                end_date: filter.end_date,
            };
            const PAGE: u32 = 1000;
            let mut rows = Vec::new();
            let mut page = 0;
            loop {
                let chunk = db.get_request_logs(&filters, page, PAGE)?;
                let n = chunk.data.len();
                rows.extend(chunk.data.iter().map(request_row));
                if n < PAGE as usize || rows.len() >= chunk.total as usize {
                    break;
                }
                page += 1;
            }
            Ok((REQUEST_COLUMNS.to_vec(), rows))
        }
        ExportDataset::Daily => {
            let stats = db.get_daily_trends(
                filter.start_date,
                filter.end_date,
                filter.app_type.as_deref(),
                filter.provider_name.as_deref(),
                filter.model.as_deref(),
            )?;
            let rows = stats
                .iter()
                .map(|d| {
                    vec![
                        json!(d.date),
                        json!(d.request_count),
                        json!(d.total_input_tokens),
                        json!(d.total_output_tokens),
                        json!(d.total_cache_creation_tokens),
                        json!(d.total_cache_read_tokens),
                        json!(d.total_tokens),
                        json!(d.total_cost),
                    ]
                })
                .collect();
            Ok((DAILY_COLUMNS.to_vec(), rows))
        }
        ExportDataset::Savings => {
            let report = db.get_cache_savings(
                filter.start_date,
                filter.end_date,
                filter.app_type.as_deref(),
            )?;
            let rows = report
                .rows
                .iter()
                .filter(|r| {
                    filter
                        .provider_name
                        .as_deref()
                        .is_none_or(|n| n == r.provider_name)
                        && filter.model.as_deref().is_none_or(|m| m == r.model)
                })
                .map(|r| {
                    vec![
                        json!(r.provider_id),
                        json!(r.provider_name),
                        json!(r.app_type),
                        json!(r.model),
                        json!(r.cache_read_tokens),
                        json!(format!("{:.6}", r.prompt_cache_saved_usd)),
                        json!(r.response_cache_hits),
                        json!(format!("{:.6}", r.response_cache_saved_usd)),
                        json!(format!("{:.6}", r.total_saved_usd)),
                        json!(r.priced),
                    ]
                })
                .collect();
            Ok((SAVINGS_COLUMNS.to_vec(), rows))
        }
    }
}

fn csv_field(value: &Value) -> String {
    let raw = match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    // Guard against formula injection when the file is opened in a spreadsheet.
    let raw = if raw.starts_with(['=', '+', '@'])
        || (raw.starts_with('-') && raw.parse::<f64>().is_err())
    {
        format!("'{raw}")
    } else {
        raw
    };
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw
    }
}

pub fn render(format: ExportFormat, columns: &[&str], rows: &[Vec<Value>]) -> String {
    match format {
        ExportFormat::Csv => {
            let mut out = columns.join(",");
            out.push_str("\r\n");
            for row in rows {
                out.push_str(&row.iter().map(csv_field).collect::<Vec<_>>().join(","));
                out.push_str("\r\n");
            }
            out
        }
        ExportFormat::Json => {
            let objects: Vec<Value> = rows
                .iter()
                .map(|row| {
                    Value::Object(
                        columns
                            .iter()
                            .zip(row)
                            .map(|(c, v)| (c.to_string(), v.clone()))
                            .collect(),
                    )
                })
                .collect();
            serde_json::to_string_pretty(&objects).unwrap_or_else(|_| "[]".into())
        }
    }
}

/// Render the dataset and write it to `path` atomically. Returns the row count.
pub fn export_to_file(
    db: &Database,
    dataset: ExportDataset,
    format: ExportFormat,
    filter: &ExportFilter,
    path: &std::path::Path,
) -> Result<usize, AppError> {
    let (columns, rows) = collect(db, dataset, filter)?;
    let text = render(format, &columns, &rows);
    crate::config::atomic_write(path, text.as_bytes())?;
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(db: &Database) {
        let conn = db.conn.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        for (i, (app, cost)) in [("claude", "0.5"), ("claude", "1.25"), ("codex", "2.0")]
            .iter()
            .enumerate()
        {
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
                 VALUES (?1, 'p1', ?2, 'model,with \"comma\"', 100, 10, ?3, 5, 200, ?4)",
                rusqlite::params![format!("r{i}"), app, cost, now - 60 * (i as i64 + 1)],
            )
            .unwrap();
        }
    }

    fn sum_cost(columns: &[&str], rows: &[Vec<Value>], col: &str) -> f64 {
        let idx = columns.iter().position(|c| *c == col).unwrap();
        rows.iter()
            .map(|r| r[idx].as_str().unwrap().parse::<f64>().unwrap())
            .sum()
    }

    #[test]
    fn exports_match_dashboard_totals_for_the_same_filter() {
        let db = Database::memory().unwrap();
        seed(&db);
        let now = chrono::Utc::now().timestamp();
        for app in [None, Some("claude")] {
            let filter = ExportFilter {
                start_date: Some(now - 3 * 86400),
                end_date: Some(now),
                app_type: app.map(String::from),
                ..Default::default()
            };
            let summary = db
                .get_usage_summary(filter.start_date, filter.end_date, app, None, None)
                .unwrap();
            let expected: f64 = summary.total_cost.parse().unwrap();

            let (cols, rows) = collect(&db, ExportDataset::Requests, &filter).unwrap();
            assert_eq!(rows.len() as u64, summary.total_requests);
            assert!((sum_cost(&cols, &rows, "total_cost_usd") - expected).abs() < 1e-6);

            let (cols, rows) = collect(&db, ExportDataset::Daily, &filter).unwrap();
            assert!((sum_cost(&cols, &rows, "total_cost_usd") - expected).abs() < 1e-6);
            let reqs = cols.iter().position(|c| *c == "request_count").unwrap();
            let total: u64 = rows.iter().map(|r| r[reqs].as_u64().unwrap()).sum();
            assert_eq!(total, summary.total_requests);
        }
    }

    #[test]
    fn csv_is_quoted_and_json_is_keyed_by_column() {
        let db = Database::memory().unwrap();
        seed(&db);
        let (cols, rows) = collect(&db, ExportDataset::Requests, &ExportFilter::default()).unwrap();
        let csv = render(ExportFormat::Csv, &cols, &rows);
        let mut lines = csv.split("\r\n");
        assert_eq!(lines.next().unwrap(), REQUEST_COLUMNS.join(","));
        assert!(csv.contains("\"model,with \"\"comma\"\"\""));
        assert_eq!(csv.matches("\r\n").count(), rows.len() + 1);

        let json: Vec<Value> =
            serde_json::from_str(&render(ExportFormat::Json, &cols, &rows)).unwrap();
        assert_eq!(json.len(), 3);
        assert_eq!(json[0]["model"], "model,with \"comma\"");
        assert_eq!(json[0].as_object().unwrap().len(), REQUEST_COLUMNS.len());
    }

    #[test]
    fn csv_neutralizes_formulas() {
        assert_eq!(csv_field(&json!("=HYPERLINK(1)")), "'=HYPERLINK(1)");
        assert_eq!(csv_field(&json!("-1.5")), "-1.5");
        assert_eq!(csv_field(&json!(42)), "42");
    }

    #[test]
    fn export_writes_the_file() {
        let db = Database::memory().unwrap();
        seed(&db);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.csv");
        let n = export_to_file(
            &db,
            ExportDataset::Daily,
            ExportFormat::Csv,
            &ExportFilter::default(),
            &path,
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(&DAILY_COLUMNS.join(",")));
        assert_eq!(text.matches("\r\n").count(), n + 1);
    }

    /// OB-05: the saved figure is in the CSV / JSON export.
    #[test]
    fn savings_dataset_exports_the_saved_figure() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                    output_cost_per_million, cache_read_cost_per_million)
                 VALUES ('claude-x', 'X', '3', '15', '0.3');
                 INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    cache_read_tokens, total_cost_usd, latency_ms, status_code, created_at)
                 VALUES ('a', 'p1', 'claude', 'claude-x', 1000000, '1', 1, 200, 100);
                 INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    latency_ms, status_code, created_at, request_tag, saved_cost_usd)
                 VALUES ('h', 'p1', 'claude', 'claude-x', 1, 200, 100, 'cache_hit', '0.3');",
            )
            .unwrap();
        }
        let (cols, rows) = collect(&db, ExportDataset::Savings, &ExportFilter::default()).unwrap();
        assert_eq!(cols, SAVINGS_COLUMNS.to_vec());
        assert_eq!(rows.len(), 1);
        assert!((sum_cost(&cols, &rows, "prompt_cache_saved_usd") - 2.7).abs() < 1e-9);
        assert!((sum_cost(&cols, &rows, "response_cache_saved_usd") - 0.3).abs() < 1e-9);
        assert!((sum_cost(&cols, &rows, "total_saved_usd") - 3.0).abs() < 1e-9);
        let csv = render(ExportFormat::Csv, &cols, &rows);
        assert!(csv.starts_with(&SAVINGS_COLUMNS.join(",")));
        let json: Vec<Value> =
            serde_json::from_str(&render(ExportFormat::Json, &cols, &rows)).unwrap();
        assert_eq!(json[0]["total_saved_usd"], "3.000000");
        assert_eq!(json[0]["response_cache_hits"], 1);
    }
}

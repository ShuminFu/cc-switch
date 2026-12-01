//! CSV / JSON export of usage data (USE-F1).
//!
//! Rows are streamed straight from SQLite into a buffered file writer, so the
//! export never holds the whole result in memory. Only usage metadata and
//! numbers are written: request/response bodies are never stored in these
//! tables, and `error_message` (which can quote an upstream response) is left
//! out on purpose.

use super::{detail_clause, param_refs, rollup_clause, UsageScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::sql_helpers::fresh_input_sql;
use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum UsageExportFormat {
    Csv,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum UsageExportDataset {
    /// One row per request (detail retention window only).
    Requests,
    /// One row per local day × app × provider × model: rolled-up history plus
    /// the detail window aggregated the same way.
    Daily,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UsageExportRequest {
    pub format: UsageExportFormat,
    pub dataset: UsageExportDataset,
    pub scope: UsageScope,
    /// Also write session rows already covered by a proxy row. They carry
    /// `dedup_superseded = 1`; summing them would double count.
    #[serde(default)]
    pub include_superseded: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UsageExportResult {
    pub rows: u64,
    pub file_path: String,
}

/// A typed export cell so CSV and JSON share one row source.
#[derive(Debug, Clone)]
enum Cell {
    Null,
    Int(i64),
    Text(String),
}

impl Cell {
    fn from_value(v: rusqlite::types::ValueRef<'_>) -> Self {
        use rusqlite::types::ValueRef;
        match v {
            ValueRef::Null => Cell::Null,
            ValueRef::Integer(i) => Cell::Int(i),
            ValueRef::Real(f) => Cell::Text(f.to_string()),
            ValueRef::Text(t) => Cell::Text(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(_) => Cell::Null,
        }
    }

    fn to_json(&self) -> serde_json::Value {
        match self {
            Cell::Null => serde_json::Value::Null,
            Cell::Int(i) => serde_json::Value::from(*i),
            Cell::Text(s) => serde_json::Value::from(s.as_str()),
        }
    }

    fn to_csv(&self) -> String {
        match self {
            Cell::Null => String::new(),
            Cell::Int(i) => i.to_string(),
            Cell::Text(s) => csv_escape(s),
        }
    }
}

/// RFC 4180 quoting. Cells that a spreadsheet would run as a formula
/// (`=`, `+`, `-`, `@` followed by text) are prefixed with `'`.
pub(crate) fn csv_escape(s: &str) -> String {
    let guarded;
    let s = if s.starts_with(['=', '+', '@', '\t', '\r'])
        || (s.starts_with('-') && s.parse::<f64>().is_err())
    {
        guarded = format!("'{s}");
        guarded.as_str()
    } else {
        s
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Columns written for the requests dataset, in order.
pub(crate) const REQUEST_COLUMNS: &[&str] = &[
    "request_id",
    "created_at",
    "created_at_local",
    "app_type",
    "provider_id",
    "provider_name",
    "model",
    "request_model",
    "pricing_model",
    "data_source",
    "session_id",
    "project",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "cache_creation_1h_tokens",
    "input_cost_usd",
    "output_cost_usd",
    "cache_read_cost_usd",
    "cache_creation_cost_usd",
    "total_cost_usd",
    "cost_multiplier",
    "cost_status",
    "status_code",
    "latency_ms",
    "first_token_ms",
    "duration_ms",
    "is_streaming",
    "dedup_superseded",
];

pub(crate) const DAILY_COLUMNS: &[&str] = &[
    "date",
    "app_type",
    "provider_id",
    "provider_name",
    "model",
    "pricing_model",
    "request_count",
    "success_count",
    "fresh_input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "total_cost_usd",
    "source",
];

fn local_iso(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

impl Database {
    /// Write the export to `file_path`; returns the number of data rows.
    pub fn export_usage(
        &self,
        request: &UsageExportRequest,
        file_path: &Path,
    ) -> Result<u64, AppError> {
        let file = std::fs::File::create(file_path).map_err(|e| AppError::IoContext {
            context: format!("create {}", file_path.display()),
            source: e,
        })?;
        let mut out = std::io::BufWriter::new(file);
        let rows = {
            let conn = lock_conn!(self.conn);
            write_export(&conn, request, &mut out)?
        };
        out.flush().map_err(|e| AppError::IoContext {
            context: format!("write {}", file_path.display()),
            source: e,
        })?;
        Ok(rows)
    }
}

/// Stream the export into any writer (unit-tested without a file).
pub(crate) fn write_export<W: Write>(
    conn: &rusqlite::Connection,
    request: &UsageExportRequest,
    out: &mut W,
) -> Result<u64, AppError> {
    let (sql, params, columns) = match request.dataset {
        UsageExportDataset::Requests => {
            let d = detail_clause(&request.scope, request.include_superseded);
            let pname = super::super::provider_name_coalesce("l", "p");
            let sql = format!(
                "SELECT l.request_id, l.created_at, NULL, l.app_type, l.provider_id, {pname},
                        l.model, l.request_model, l.pricing_model,
                        COALESCE(l.data_source, 'proxy'), l.session_id, l.project,
                        l.input_tokens, l.output_tokens, l.cache_read_tokens,
                        l.cache_creation_tokens, COALESCE(l.cache_creation_1h_tokens, 0),
                        l.input_cost_usd, l.output_cost_usd, l.cache_read_cost_usd,
                        l.cache_creation_cost_usd, l.total_cost_usd, l.cost_multiplier,
                        l.cost_status, l.status_code, l.latency_ms, l.first_token_ms,
                        l.duration_ms, l.is_streaming, COALESCE(l.dedup_superseded, 0)
                 FROM proxy_request_logs l {join} {where_clause}
                 ORDER BY l.created_at ASC, l.request_id ASC",
                join = d.join,
                where_clause = d.where_clause,
            );
            (sql, d.params, REQUEST_COLUMNS)
        }
        UsageExportDataset::Daily => {
            let d = detail_clause(&request.scope, false);
            let r = rollup_clause(&request.scope)?;
            let pname_l = super::super::provider_name_coalesce("l", "p");
            let pname_r = super::super::provider_name_coalesce("r", "p");
            let fresh_l = fresh_input_sql("l");
            let fresh_r = fresh_input_sql("r");
            let model_l = super::super::effective_model_sql("l");
            let sql = format!(
                "SELECT * FROM (
                    SELECT date(l.created_at, 'unixepoch', 'localtime') AS day, l.app_type,
                           l.provider_id, {pname_l}, l.model,
                           {model_l} AS pricing_model,
                           COUNT(*),
                           SUM(CASE WHEN l.status_code >= 200 AND l.status_code < 300 THEN 1 ELSE 0 END),
                           SUM({fresh_l}), SUM(l.output_tokens), SUM(l.cache_read_tokens),
                           SUM(l.cache_creation_tokens),
                           printf('%.9f', COALESCE(SUM(l.total_cost_nanos), 0) / 1000000000.0),
                           'detail'
                    FROM proxy_request_logs l {dj} {dw}
                    GROUP BY day, l.app_type, l.provider_id, l.model, pricing_model
                    UNION ALL
                    SELECT r.date, r.app_type, r.provider_id, {pname_r}, r.model,
                           COALESCE(NULLIF(r.pricing_model, ''), r.model),
                           SUM(r.request_count), SUM(r.success_count),
                           SUM({fresh_r}), SUM(r.output_tokens), SUM(r.cache_read_tokens),
                           SUM(r.cache_creation_tokens),
                           printf('%.9f', COALESCE(SUM(r.total_cost_nanos), 0) / 1000000000.0),
                           'rollup'
                    FROM usage_daily_rollups r {rj} {rw}
                    GROUP BY r.date, r.app_type, r.provider_id, r.model, 6
                 ) ORDER BY 1 ASC, 2 ASC, 3 ASC, 5 ASC",
                dj = d.join,
                dw = d.where_clause,
                rj = r.join,
                rw = r.where_clause,
            );
            let mut params = d.params;
            params.extend(r.params);
            (sql, params, DAILY_COLUMNS)
        }
    };

    let mut stmt = conn.prepare(&sql)?;
    let refs = param_refs(&params);
    let mut rows = stmt.query(refs.as_slice())?;
    let io = |e: std::io::Error| AppError::IoContext {
        context: "write usage export".to_string(),
        source: e,
    };

    match request.format {
        UsageExportFormat::Csv => {
            writeln!(out, "{}", columns.join(",")).map_err(io)?;
        }
        UsageExportFormat::Json => {
            out.write_all(b"[").map_err(io)?;
        }
    }

    let is_requests = request.dataset == UsageExportDataset::Requests;
    let mut count: u64 = 0;
    while let Some(row) = rows.next()? {
        let mut cells: Vec<Cell> = (0..columns.len())
            .map(|i| row.get_ref(i).map(Cell::from_value))
            .collect::<Result<_, _>>()?;
        if is_requests {
            // created_at_local is derived here so it follows the current timezone
            if let Cell::Int(ts) = cells[1] {
                cells[2] = Cell::Text(local_iso(ts));
            }
        }
        match request.format {
            UsageExportFormat::Csv => {
                let line = cells.iter().map(Cell::to_csv).collect::<Vec<_>>().join(",");
                writeln!(out, "{line}").map_err(io)?;
            }
            UsageExportFormat::Json => {
                let obj: serde_json::Map<String, serde_json::Value> = columns
                    .iter()
                    .zip(cells.iter())
                    .map(|(k, v)| ((*k).to_string(), v.to_json()))
                    .collect();
                if count > 0 {
                    out.write_all(b",").map_err(io)?;
                }
                out.write_all(b"\n").map_err(io)?;
                serde_json::to_writer(&mut *out, &obj)
                    .map_err(|e| AppError::JsonSerialize { source: e })?;
            }
        }
        count += 1;
    }

    if request.format == UsageExportFormat::Json {
        out.write_all(b"\n]\n").map_err(io)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;

    fn insert(conn: &rusqlite::Connection, id: &str, source: &str, ts: i64, superseded: i64) {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, pricing_model,
                input_tokens, output_tokens, total_cost_usd, latency_ms, status_code,
                created_at, data_source, dedup_superseded, error_message
            ) VALUES (?1, 'p1', 'claude', 'claude-sonnet', 'claude-sonnet', 'claude-sonnet',
                      100, 50, '0.0015', 10, 200, ?2, ?3, ?4, 'upstream said: secret body')",
            rusqlite::params![id, ts, source, superseded],
        )
        .unwrap();
    }

    fn request(format: UsageExportFormat, dataset: UsageExportDataset) -> UsageExportRequest {
        UsageExportRequest {
            format,
            dataset,
            scope: UsageScope::default(),
            include_superseded: false,
        }
    }

    #[test]
    fn csv_export_includes_pricing_source_and_dedup_columns() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        insert(&conn, "a", "proxy", now - 10, 0);
        insert(&conn, "b,quoted", "session_log", now - 5, 1);

        let mut buf = Vec::new();
        let rows = write_export(
            &conn,
            &request(UsageExportFormat::Csv, UsageExportDataset::Requests),
            &mut buf,
        )
        .unwrap();
        assert_eq!(rows, 1, "superseded rows are skipped by default");
        let text = String::from_utf8(buf).unwrap();
        let header = text.lines().next().unwrap();
        assert!(header.contains("pricing_model"));
        assert!(header.contains("data_source"));
        assert!(header.contains("dedup_superseded"));
        assert!(
            !text.contains("secret body"),
            "error messages are not exported"
        );

        let mut req = request(UsageExportFormat::Csv, UsageExportDataset::Requests);
        req.include_superseded = true;
        let mut buf = Vec::new();
        assert_eq!(write_export(&conn, &req, &mut buf).unwrap(), 2);
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("\"b,quoted\""));
        let last = text.lines().last().unwrap();
        assert!(
            last.ends_with(",1"),
            "dedup flag is the last column: {last}"
        );
    }

    #[test]
    fn json_export_is_a_valid_array_and_applies_filters() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        insert(&conn, "old", "proxy", now - 3600, 0);
        insert(&conn, "new", "proxy", now - 10, 0);

        let mut req = request(UsageExportFormat::Json, UsageExportDataset::Requests);
        req.scope.start_date = Some(now - 60);
        let mut buf = Vec::new();
        assert_eq!(write_export(&conn, &req, &mut buf).unwrap(), 1);
        let parsed: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["request_id"], "new");
        assert_eq!(arr[0]["pricing_model"], "claude-sonnet");
        assert_eq!(arr[0]["dedup_superseded"], 0);

        // Empty result is still valid JSON
        req.scope.start_date = Some(now + 60);
        let mut buf = Vec::new();
        assert_eq!(write_export(&conn, &req, &mut buf).unwrap(), 0);
        let parsed: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        assert!(parsed.as_array().unwrap().is_empty());
    }

    #[test]
    fn daily_export_merges_rollups_and_detail() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        insert(&conn, "a", "proxy", now - 10, 0);
        insert(&conn, "b", "proxy", now - 5, 0);
        conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model,
                request_count, success_count, input_tokens, output_tokens, total_cost_usd)
             VALUES ('2020-01-02', 'claude', 'p1', 'claude-sonnet', 7, 7, 700, 70, '1.5')",
            [],
        )
        .unwrap();

        let mut buf = Vec::new();
        let rows = write_export(
            &conn,
            &request(UsageExportFormat::Json, UsageExportDataset::Daily),
            &mut buf,
        )
        .unwrap();
        assert_eq!(rows, 2);
        let parsed: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr[0]["date"], "2020-01-02");
        assert_eq!(arr[0]["source"], "rollup");
        assert_eq!(arr[0]["total_cost_usd"], "1.500000000");
        assert_eq!(arr[1]["request_count"], 2);
        assert_eq!(arr[1]["source"], "detail");
        assert_eq!(arr[1]["total_cost_usd"], "0.003000000");
    }

    #[test]
    fn csv_escape_quotes_and_neutralises_formulas() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_escape("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(csv_escape("-1.5"), "-1.5");
        assert_eq!(csv_escape("-cmd"), "'-cmd");
    }
}

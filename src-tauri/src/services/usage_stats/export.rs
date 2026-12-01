//! Usage export (CCS-737): request logs and a monthly cost report as CSV or
//! JSON, streamed to a writer.
//!
//! Request logs are read in keyset-paginated batches of [`EXPORT_BATCH_ROWS`]
//! (`created_at, rowid` order). The database lock is taken per batch and
//! released before the batch is written out, so an export of millions of rows
//! neither holds the shared connection (the proxy and dashboard keep working)
//! nor buffers more than one batch in memory.

use std::io::Write;

use crate::services::usage_stats::*;

/// Rows read per database round trip.
pub(crate) const EXPORT_BATCH_ROWS: usize = 5_000;

/// What to export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum UsageExportKind {
    /// One row per request log.
    Requests,
    /// One row per month × app × provider × model, from logs and rollups.
    MonthlyReport,
}

/// Output encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum UsageExportFormat {
    Csv,
    Json,
}

impl UsageExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

/// Outcome of an export.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageExportStats {
    /// Data rows written (header excluded).
    pub rows: u64,
    /// Database round trips; each held the lock for one batch only.
    pub batches: u64,
}

/// One exported request log.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RequestExportRow {
    request_id: String,
    created_at: i64,
    created_at_local: String,
    app_type: String,
    provider_id: String,
    provider_name: String,
    model: String,
    request_model: Option<String>,
    pricing_model: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
    input_cost_usd: String,
    output_cost_usd: String,
    cache_read_cost_usd: String,
    cache_creation_cost_usd: String,
    total_cost_usd: String,
    cost_multiplier: String,
    status_code: i64,
    latency_ms: i64,
    first_token_ms: Option<i64>,
    duration_ms: Option<i64>,
    is_streaming: bool,
    data_source: String,
    session_id: Option<String>,
    error_message: Option<String>,
    /// Inbound API key of the request: id and name (CCS-1309).
    inbound_key_id: Option<String>,
    inbound_key: Option<String>,
}

const REQUEST_COLUMNS: &[&str] = &[
    "request_id",
    "created_at",
    "created_at_local",
    "app_type",
    "provider_id",
    "provider_name",
    "model",
    "request_model",
    "pricing_model",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "input_cost_usd",
    "output_cost_usd",
    "cache_read_cost_usd",
    "cache_creation_cost_usd",
    "total_cost_usd",
    "cost_multiplier",
    "status_code",
    "latency_ms",
    "first_token_ms",
    "duration_ms",
    "is_streaming",
    "data_source",
    "session_id",
    "error_message",
    "inbound_key_id",
    // The key's name. Every other CSV column is snake_case; this one is
    // spelled as CCS-1309 names it (and as the JSON export's field), since
    // spreadsheets and scripts built on that ticket look it up by this name.
    "inboundKey",
];

impl RequestExportRow {
    fn csv_fields(&self) -> Vec<CsvField<'_>> {
        use CsvField::{Int, OptInt, OptText, Text};
        vec![
            Text(&self.request_id),
            Int(self.created_at),
            Text(&self.created_at_local),
            Text(&self.app_type),
            Text(&self.provider_id),
            Text(&self.provider_name),
            Text(&self.model),
            OptText(self.request_model.as_deref()),
            OptText(self.pricing_model.as_deref()),
            Int(self.input_tokens),
            Int(self.output_tokens),
            Int(self.cache_read_tokens),
            Int(self.cache_creation_tokens),
            CsvField::Number(&self.input_cost_usd),
            CsvField::Number(&self.output_cost_usd),
            CsvField::Number(&self.cache_read_cost_usd),
            CsvField::Number(&self.cache_creation_cost_usd),
            CsvField::Number(&self.total_cost_usd),
            CsvField::Number(&self.cost_multiplier),
            Int(self.status_code),
            Int(self.latency_ms),
            OptInt(self.first_token_ms),
            OptInt(self.duration_ms),
            Int(self.is_streaming as i64),
            Text(&self.data_source),
            OptText(self.session_id.as_deref()),
            OptText(self.error_message.as_deref()),
            OptText(self.inbound_key_id.as_deref()),
            OptText(self.inbound_key.as_deref()),
        ]
    }
}

/// One monthly cost report line.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MonthlyReportRow {
    pub month: String,
    pub app_type: String,
    pub provider_name: String,
    pub model: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_creation_tokens: i64,
    pub total_cost_usd: String,
}

const MONTHLY_COLUMNS: &[&str] = &[
    "month",
    "app_type",
    "provider_name",
    "model",
    "requests",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "total_cost_usd",
];

impl MonthlyReportRow {
    fn csv_fields(&self) -> Vec<CsvField<'_>> {
        use CsvField::{Int, Number, Text};
        vec![
            Text(&self.month),
            Text(&self.app_type),
            Text(&self.provider_name),
            Text(&self.model),
            Int(self.requests),
            Int(self.input_tokens),
            Int(self.output_tokens),
            Int(self.cache_read_tokens),
            Int(self.cache_creation_tokens),
            Number(&self.total_cost_usd),
        ]
    }
}

enum CsvField<'a> {
    Text(&'a str),
    OptText(Option<&'a str>),
    /// A decimal string produced by us (never needs quoting or neutralising).
    Number(&'a str),
    Int(i64),
    OptInt(Option<i64>),
}

/// Write one CSV field. Text is quoted when needed (RFC 4180) and cells
/// starting with `=`, `+`, `-`, `@`, tab or CR are prefixed with `'` so
/// spreadsheets do not evaluate them as formulas.
fn write_csv_field(out: &mut impl Write, field: &CsvField<'_>) -> std::io::Result<()> {
    let text = match field {
        CsvField::Int(v) => return write!(out, "{v}"),
        CsvField::OptInt(Some(v)) => return write!(out, "{v}"),
        CsvField::OptInt(None) | CsvField::OptText(None) => return Ok(()),
        CsvField::Number(v) => return out.write_all(v.as_bytes()),
        CsvField::Text(v) | CsvField::OptText(Some(v)) => *v,
    };
    let neutralise = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let quote = neutralise || text.contains([',', '"', '\n', '\r']);
    if !quote {
        return out.write_all(text.as_bytes());
    }
    out.write_all(b"\"")?;
    if neutralise {
        out.write_all(b"'")?;
    }
    out.write_all(text.replace('"', "\"\"").as_bytes())?;
    out.write_all(b"\"")
}

fn write_csv_row(out: &mut impl Write, fields: &[CsvField<'_>]) -> std::io::Result<()> {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_csv_field(out, field)?;
    }
    out.write_all(b"\r\n")
}

fn write_csv_header(out: &mut impl Write, columns: &[&str]) -> std::io::Result<()> {
    out.write_all(columns.join(",").as_bytes())?;
    out.write_all(b"\r\n")
}

/// Streams a JSON array one element at a time.
struct JsonArrayWriter {
    first: bool,
}

impl JsonArrayWriter {
    fn begin(out: &mut impl Write) -> std::io::Result<Self> {
        out.write_all(b"[")?;
        Ok(Self { first: true })
    }

    fn item(&mut self, out: &mut impl Write, value: &impl Serialize) -> std::io::Result<()> {
        out.write_all(if self.first { b"\n" } else { b",\n" })?;
        self.first = false;
        serde_json::to_writer(&mut *out, value).map_err(std::io::Error::other)
    }

    fn end(self, out: &mut impl Write) -> std::io::Result<()> {
        out.write_all(if self.first { b"]\n" } else { b"\n]\n" })
    }
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::Message(format!("写入导出文件失败: {e}"))
}

fn local_rfc3339(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

/// WHERE conditions + params shared by the request export (dashboard filter
/// semantics: folded app type, provider display name, effective model).
fn request_conditions(filters: &LogFilters) -> (Vec<String>, Vec<Box<dyn rusqlite::ToSql>>) {
    let mut conditions = vec![effective_usage_log_filter("l")];
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    if let Some(app_type) = &filters.app_type {
        conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
        params.push(Box::new(app_type.clone()));
    }
    push_provider_model_filters(
        &mut conditions,
        &mut params,
        "l",
        "p",
        filters.provider_name.as_deref(),
        filters.model.as_deref(),
    );
    if let Some(status) = filters.status_code {
        conditions.push("l.status_code = ?".to_string());
        params.push(Box::new(status as i64));
    }
    if let Some(start) = filters.start_date {
        conditions.push("l.created_at >= ?".to_string());
        params.push(Box::new(start));
    }
    if let Some(end) = filters.end_date {
        conditions.push("l.created_at <= ?".to_string());
        params.push(Box::new(end));
    }
    if let Some(key) = &filters.inbound_key_id {
        conditions.push("l.inbound_key_id = ?".to_string());
        params.push(Box::new(key.clone()));
    }
    (conditions, params)
}

impl Database {
    /// Stream the request logs matching `filters` to `out`.
    pub fn export_request_logs(
        &self,
        filters: &LogFilters,
        format: UsageExportFormat,
        out: &mut impl Write,
    ) -> Result<UsageExportStats, AppError> {
        let (conditions, base_params) = request_conditions(filters);
        let pname = provider_name_coalesce("l", "p");
        let sql = format!(
            "SELECT l.request_id, l.created_at, l.app_type, l.provider_id, {pname},
                    l.model, l.request_model, l.pricing_model,
                    l.input_tokens, l.output_tokens, l.cache_read_tokens, l.cache_creation_tokens,
                    l.input_cost_usd, l.output_cost_usd, l.cache_read_cost_usd,
                    l.cache_creation_cost_usd, l.total_cost_usd, l.cost_multiplier,
                    l.status_code, l.latency_ms, l.first_token_ms, l.duration_ms, l.is_streaming,
                    {data_source}, l.session_id, l.error_message, l.rowid,
                    l.inbound_key_id, k.name
             FROM proxy_request_logs l
             LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type
             LEFT JOIN inbound_api_keys k ON k.id = l.inbound_key_id
             WHERE {conditions}
               AND (l.created_at > ? OR (l.created_at = ? AND l.rowid > ?))
             ORDER BY l.created_at ASC, l.rowid ASC
             LIMIT {EXPORT_BATCH_ROWS}",
            data_source = data_source_expr("l"),
            conditions = conditions.join(" AND "),
        );

        let mut stats = UsageExportStats::default();
        let mut json = None;
        match format {
            UsageExportFormat::Csv => write_csv_header(out, REQUEST_COLUMNS).map_err(io_error)?,
            UsageExportFormat::Json => json = Some(JsonArrayWriter::begin(out).map_err(io_error)?),
        }

        // Keyset cursor: (created_at, rowid) of the last exported row.
        let mut cursor: (i64, i64) = (i64::MIN, i64::MIN);
        loop {
            let batch: Vec<(RequestExportRow, i64)> = {
                let conn = lock_conn!(self.conn);
                let mut stmt = conn.prepare_cached(&sql)?;
                let mut params: Vec<&dyn rusqlite::ToSql> =
                    base_params.iter().map(|p| p.as_ref()).collect();
                params.extend([
                    &cursor.0 as &dyn rusqlite::ToSql,
                    &cursor.0 as &dyn rusqlite::ToSql,
                    &cursor.1 as &dyn rusqlite::ToSql,
                ]);
                let rows = stmt.query_map(params.as_slice(), |row| {
                    let created_at: i64 = row.get(1)?;
                    Ok((
                        RequestExportRow {
                            request_id: row.get(0)?,
                            created_at,
                            created_at_local: local_rfc3339(created_at),
                            app_type: row.get(2)?,
                            provider_id: row.get(3)?,
                            provider_name: row.get(4)?,
                            model: row.get(5)?,
                            request_model: row.get(6)?,
                            pricing_model: row.get(7)?,
                            input_tokens: row.get(8)?,
                            output_tokens: row.get(9)?,
                            cache_read_tokens: row.get(10)?,
                            cache_creation_tokens: row.get(11)?,
                            input_cost_usd: row.get(12)?,
                            output_cost_usd: row.get(13)?,
                            cache_read_cost_usd: row.get(14)?,
                            cache_creation_cost_usd: row.get(15)?,
                            total_cost_usd: row.get(16)?,
                            cost_multiplier: row.get(17)?,
                            status_code: row.get(18)?,
                            latency_ms: row.get(19)?,
                            first_token_ms: row.get(20)?,
                            duration_ms: row.get(21)?,
                            is_streaming: row.get::<_, i64>(22)? != 0,
                            data_source: row.get(23)?,
                            session_id: row.get(24)?,
                            error_message: row.get(25)?,
                            inbound_key_id: row.get(27)?,
                            inbound_key: row.get(28)?,
                        },
                        row.get::<_, i64>(26)?,
                    ))
                })?;
                rows.collect::<Result<_, _>>()?
            }; // lock released before writing
            stats.batches += 1;
            let Some((last, last_rowid)) = batch.last() else {
                break;
            };
            cursor = (last.created_at, *last_rowid);
            let full = batch.len() == EXPORT_BATCH_ROWS;
            for (row, _) in &batch {
                match json.as_mut() {
                    Some(json) => json.item(out, row),
                    None => write_csv_row(out, &row.csv_fields()),
                }
                .map_err(io_error)?;
                stats.rows += 1;
            }
            if !full {
                break;
            }
        }

        if let Some(json) = json {
            json.end(out).map_err(io_error)?;
        }
        out.flush().map_err(io_error)?;
        Ok(stats)
    }

    /// Monthly cost report (local months) per app, provider and model,
    /// combining detail logs and daily rollups like the dashboard does.
    pub(crate) fn monthly_cost_report(
        &self,
        filters: &LogFilters,
    ) -> Result<Vec<MonthlyReportRow>, AppError> {
        let (detail_conditions, mut params) = request_conditions(filters);

        let mut rollup_conditions = Vec::new();
        let bounds = compute_rollup_date_bounds(filters.start_date, filters.end_date)?;
        push_rollup_date_filters(&mut rollup_conditions, &mut params, "r.date", &bounds);
        if let Some(app_type) = &filters.app_type {
            rollup_conditions.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
            params.push(Box::new(app_type.clone()));
        }
        push_provider_model_filters(
            &mut rollup_conditions,
            &mut params,
            "r",
            "p",
            filters.provider_name.as_deref(),
            filters.model.as_deref(),
        );
        // Rollups carry no status code or key: those filters exclude them.
        if filters.status_code.is_some() || filters.inbound_key_id.is_some() {
            rollup_conditions.push("1 = 0".to_string());
        }
        let rollup_where = if rollup_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", rollup_conditions.join(" AND "))
        };

        let sql = format!(
            "SELECT month, app_type, provider_name, model,
                    SUM(requests), SUM(input_tokens), SUM(output_tokens),
                    SUM(cache_read_tokens), SUM(cache_creation_tokens), SUM(cost)
             FROM (
                SELECT strftime('%Y-%m', l.created_at, 'unixepoch', 'localtime') AS month,
                       {l_app} AS app_type, {l_name} AS provider_name, {l_model} AS model,
                       1 AS requests, {l_input} AS input_tokens, l.output_tokens AS output_tokens,
                       l.cache_read_tokens AS cache_read_tokens,
                       l.cache_creation_tokens AS cache_creation_tokens,
                       CAST(l.total_cost_usd AS REAL) AS cost
                FROM proxy_request_logs l
                LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type
                WHERE {detail_where}
                UNION ALL
                SELECT substr(r.date, 1, 7), {r_app}, {r_name}, {r_model},
                       r.request_count, {r_input}, r.output_tokens, r.cache_read_tokens,
                       r.cache_creation_tokens, CAST(r.total_cost_usd AS REAL)
                FROM usage_daily_rollups r
                {r_join}
                {rollup_where}
             )
             GROUP BY month, app_type, provider_name, model
             ORDER BY month, app_type, provider_name, model",
            l_app = folded_app_type_sql("l.app_type"),
            l_name = provider_name_coalesce("l", "p"),
            l_model = effective_model_sql("l"),
            l_input = fresh_input_sql("l"),
            detail_where = detail_conditions.join(" AND "),
            r_app = folded_app_type_sql("r.app_type"),
            r_name = provider_name_coalesce("r", "p"),
            r_model = effective_model_sql("r"),
            r_input = fresh_input_sql("r"),
            r_join = providers_join("r", "p"),
        );

        let conn = lock_conn!(self.conn);
        let mut stmt = conn.prepare(&sql)?;
        let params: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let rows = stmt.query_map(params.as_slice(), |row| {
            Ok(MonthlyReportRow {
                month: row.get(0)?,
                app_type: row.get(1)?,
                provider_name: row.get(2)?,
                model: row.get(3)?,
                requests: row.get(4)?,
                input_tokens: row.get(5)?,
                output_tokens: row.get(6)?,
                cache_read_tokens: row.get(7)?,
                cache_creation_tokens: row.get(8)?,
                total_cost_usd: format!("{:.6}", row.get::<_, f64>(9)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Write the monthly cost report to `out`.
    pub fn export_monthly_report(
        &self,
        filters: &LogFilters,
        format: UsageExportFormat,
        out: &mut impl Write,
    ) -> Result<UsageExportStats, AppError> {
        let rows = self.monthly_cost_report(filters)?;
        match format {
            UsageExportFormat::Csv => {
                write_csv_header(out, MONTHLY_COLUMNS).map_err(io_error)?;
                for row in &rows {
                    write_csv_row(out, &row.csv_fields()).map_err(io_error)?;
                }
            }
            UsageExportFormat::Json => {
                let mut json = JsonArrayWriter::begin(out).map_err(io_error)?;
                for row in &rows {
                    json.item(out, row).map_err(io_error)?;
                }
                json.end(out).map_err(io_error)?;
            }
        }
        out.flush().map_err(io_error)?;
        Ok(UsageExportStats {
            rows: rows.len() as u64,
            batches: 1,
        })
    }

    /// Export `kind` in `format` to `out`.
    pub fn export_usage(
        &self,
        kind: UsageExportKind,
        format: UsageExportFormat,
        filters: &LogFilters,
        out: &mut impl Write,
    ) -> Result<UsageExportStats, AppError> {
        match kind {
            UsageExportKind::Requests => self.export_request_logs(filters, format, out),
            UsageExportKind::MonthlyReport => self.export_monthly_report(filters, format, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(
        conn: &Connection,
        id: &str,
        app: &str,
        created_at: i64,
        cost: &str,
        error: Option<&str>,
    ) {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                total_cost_usd, latency_ms, status_code, created_at, data_source, error_message
            ) VALUES (?1, 'p1', ?2, 'model-x', 'model-x', 100, 10, 0, 0, ?3, 5, 200, ?4, 'proxy', ?5)",
            params![id, app, cost, created_at, error],
        )
        .unwrap();
    }

    #[test]
    fn csv_export_escapes_and_neutralises_formulas() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                "a",
                "claude",
                1_000,
                "0.5",
                Some("=HYPERLINK(\"x\"), boom"),
            );
            insert(&conn, "b", "codex", 2_000, "1.25", None);
        }
        let mut out = Vec::new();
        let stats =
            db.export_request_logs(&LogFilters::default(), UsageExportFormat::Csv, &mut out)?;
        assert_eq!(stats.rows, 2);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[0], REQUEST_COLUMNS.join(","));
        assert!(lines[1].starts_with("a,1000,"), "{}", lines[1]);
        assert!(
            // error_message, then the empty inbound key columns.
            lines[1].ends_with(",\"'=HYPERLINK(\"\"x\"\"), boom\",,"),
            "{}",
            lines[1]
        );
        assert!(lines[2].starts_with("b,2000,"), "{}", lines[2]);
        assert_eq!(
            lines[1].matches(',').count(),
            lines[2].matches(',').count() + 1
        );
        Ok(())
    }

    /// CCS-1309: the key filter, the key columns of the export and the
    /// per-key breakdown, checked against a plain SQL sum.
    #[test]
    fn per_key_filter_export_and_breakdown() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO inbound_api_keys (id, name, key_hash, key_prefix, created_at)
                 VALUES ('k1', 'Laptop', 'h1', 'ccsk-1', 1)",
                [],
            )?;
            for (id, cost, key) in [
                ("a", "0.5", Some("k1")),
                ("b", "1.25", Some("k1")),
                ("c", "2", Some("gone")),
                ("d", "9", None),
            ] {
                insert(&conn, id, "claude", 1_000, cost, None);
                conn.execute(
                    "UPDATE proxy_request_logs SET inbound_key_id = ?2 WHERE request_id = ?1",
                    params![id, key],
                )?;
            }
        }
        let filters = LogFilters {
            inbound_key_id: Some("k1".into()),
            ..Default::default()
        };
        let mut out = Vec::new();
        let stats = db.export_request_logs(&filters, UsageExportFormat::Csv, &mut out)?;
        assert_eq!(stats.rows, 2);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert!(
            lines[0].ends_with(",inbound_key_id,inboundKey"),
            "{}",
            lines[0]
        );
        assert!(lines[1].ends_with(",k1,Laptop"), "{}", lines[1]);
        assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 2);
        assert_eq!(
            db.get_request_logs(&filters, 0, 10)?.data[0]
                .inbound_key_id
                .as_deref(),
            Some("k1")
        );

        let breakdown = db.get_inbound_key_stats(None, None, None)?;
        let sql_sum = |key: &str| -> f64 {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT SUM(CAST(total_cost_usd AS REAL)) FROM proxy_request_logs
                 WHERE inbound_key_id = ?1",
                [key],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(breakdown.len(), 2, "unattributed rows are not a key");
        for stat in &breakdown {
            let total: f64 = stat.total_cost.parse().unwrap();
            assert!((total - sql_sum(&stat.key_id)).abs() < 1e-9);
        }
        let k1 = breakdown.iter().find(|s| s.key_id == "k1").unwrap();
        assert_eq!(k1.key_name.as_deref(), Some("Laptop"));
        assert_eq!(k1.request_count, 2);
        assert_eq!(k1.total_tokens, 220);
        let gone = breakdown.iter().find(|s| s.key_id == "gone").unwrap();
        assert_eq!(gone.key_name, None);
        Ok(())
    }

    #[test]
    fn json_export_is_a_valid_array_and_honours_filters() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(&conn, "a", "claude", 1_000, "0.5", None);
            insert(&conn, "b", "codex", 2_000, "1.25", None);
            insert(&conn, "c", "claude-desktop", 3_000, "2", None);
        }
        let filters = LogFilters {
            app_type: Some("claude".to_string()),
            ..Default::default()
        };
        let mut out = Vec::new();
        db.export_request_logs(&filters, UsageExportFormat::Json, &mut out)?;
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out).unwrap();
        let ids: Vec<&str> = rows
            .iter()
            .map(|r| r["requestId"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["a", "c"], "claude-desktop folds into claude");
        assert_eq!(rows[1]["totalCostUsd"], "2");

        let mut empty = Vec::new();
        db.export_request_logs(
            &LogFilters {
                app_type: Some("gemini".to_string()),
                ..Default::default()
            },
            UsageExportFormat::Json,
            &mut empty,
        )?;
        assert_eq!(
            serde_json::from_slice::<Vec<serde_json::Value>>(&empty).unwrap(),
            Vec::<serde_json::Value>::new()
        );
        Ok(())
    }

    #[test]
    fn batches_cover_rows_with_equal_timestamps() -> Result<(), AppError> {
        let db = Database::memory()?;
        let n = EXPORT_BATCH_ROWS * 2 + 7;
        {
            let conn = lock_conn!(db.conn);
            for i in 0..n {
                // many rows share a timestamp: the keyset cursor must use rowid too
                insert(
                    &conn,
                    &format!("r{i:06}"),
                    "claude",
                    1_000 + (i / 1_000) as i64,
                    "0",
                    None,
                );
            }
        }
        let mut out = Vec::new();
        let stats =
            db.export_request_logs(&LogFilters::default(), UsageExportFormat::Csv, &mut out)?;
        assert_eq!(stats.rows, n as u64);
        assert_eq!(stats.batches, 3);
        let text = String::from_utf8(out).unwrap();
        let mut ids: Vec<&str> = text
            .split("\r\n")
            .skip(1)
            .filter(|l| !l.is_empty())
            .map(|l| l.split(',').next().unwrap())
            .collect();
        ids.dedup();
        assert_eq!(ids.len(), n);
        Ok(())
    }

    #[test]
    fn monthly_report_combines_logs_and_rollups() -> Result<(), AppError> {
        let db = Database::memory()?;
        let ts = |y, m, d| {
            Local
                .with_ymd_and_hms(y, m, d, 12, 0, 0)
                .single()
                .unwrap()
                .timestamp()
        };
        {
            let conn = lock_conn!(db.conn);
            insert(&conn, "a", "claude", ts(2026, 10, 3), "1.5", None);
            insert(&conn, "b", "claude-desktop", ts(2026, 10, 20), "0.5", None);
            insert(&conn, "c", "claude", ts(2026, 11, 2), "2", None);
            conn.execute(
                "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count,
                    input_tokens, output_tokens, total_cost_usd)
                 VALUES ('2026-09-15', 'claude', 'p1', 'model-x', 4, 400, 40, '3.25')",
                [],
            )?;
        }
        let rows = db.monthly_cost_report(&LogFilters::default())?;
        let summary: Vec<(&str, &str, i64, &str)> = rows
            .iter()
            .map(|r| {
                (
                    r.month.as_str(),
                    r.app_type.as_str(),
                    r.requests,
                    r.total_cost_usd.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("2026-09", "claude", 4, "3.250000"),
                ("2026-10", "claude", 2, "2.000000"),
                ("2026-11", "claude", 1, "2.000000"),
            ]
        );

        let mut out = Vec::new();
        let stats =
            db.export_monthly_report(&LogFilters::default(), UsageExportFormat::Csv, &mut out)?;
        assert_eq!(stats.rows, 3);
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("month,app_type,provider_name,model,requests,"));
        assert!(text.contains("\r\n2026-10,claude,"));
        Ok(())
    }

    /// Counts bytes and lines without keeping them (a 1M-row export must not
    /// be buffered anywhere).
    #[derive(Default)]
    struct CountingSink {
        bytes: u64,
        lines: u64,
    }

    impl Write for CountingSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.bytes += buf.len() as u64;
            self.lines += buf.iter().filter(|&&b| b == b'\n').count() as u64;
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// CCS-737 AC: exporting 1M rows streams in bounded batches and never
    /// holds the shared database lock long enough to stall other users (the
    /// UI / proxy) — another thread keeps acquiring the lock throughout.
    #[test]
    fn million_row_export_streams_without_blocking_the_database() -> Result<(), AppError> {
        const ROWS: i64 = 1_000_000;
        let db = std::sync::Arc::new(Database::memory()?);
        {
            let conn = lock_conn!(db.conn);
            // Keep the in-memory fixture small (other tests run in parallel):
            // only the created_at index the export walks is needed.
            let indexes: Vec<String> = conn
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'index'
                       AND tbl_name = 'proxy_request_logs' AND sql IS NOT NULL
                       AND name != 'idx_request_logs_created_at'",
                )?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for index in indexes {
                conn.execute(&format!("DROP INDEX \"{index}\""), [])?;
            }
            conn.execute(
                "WITH RECURSIVE seq(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM seq WHERE i + 1 < ?1)
                 INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, total_cost_usd, latency_ms, status_code,
                    created_at, data_source
                 )
                 SELECT 'req-' || i, 'p1', 'claude', 'model-x', 'model-x', 100, 10, '0.001', 5, 200,
                        1700000000 + i / 3, 'proxy'
                 FROM seq",
                [ROWS],
            )?;
        }

        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let prober = {
            let db = db.clone();
            let done = done.clone();
            std::thread::spawn(move || {
                let mut max_wait = std::time::Duration::ZERO;
                let mut acquisitions = 0u64;
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    let started = std::time::Instant::now();
                    let conn = db.conn.lock().unwrap();
                    max_wait = max_wait.max(started.elapsed());
                    acquisitions += 1;
                    drop(conn);
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                (max_wait, acquisitions)
            })
        };

        let mut sink = CountingSink::default();
        let stats =
            db.export_request_logs(&LogFilters::default(), UsageExportFormat::Csv, &mut sink)?;
        done.store(true, std::sync::atomic::Ordering::Release);
        let (max_wait, acquisitions) = prober.join().unwrap();

        assert_eq!(stats.rows, ROWS as u64);
        assert_eq!(sink.lines, ROWS as u64 + 1, "header + one line per row");
        assert!(stats.batches >= (ROWS as u64) / EXPORT_BATCH_ROWS as u64);
        assert!(
            acquisitions > stats.batches / 2,
            "other users got the lock between batches ({acquisitions} acquisitions)"
        );
        assert!(
            max_wait < std::time::Duration::from_secs(2),
            "lock held for one batch at most, waited {max_wait:?}"
        );
        Ok(())
    }
}

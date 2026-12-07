//! 请求日志 CSV 导出
//!
//! 按当前筛选条件把请求日志逐页（keyset 分页）读出并写成 CSV：
//! - 口径与表格一致：共用 [`request_log_where`](super::usage_stats::request_log_where)
//!   的筛选与排序，并做同样的成本回填；
//! - 每页单独持锁，格式化与文件写入都在锁外进行，不阻塞代理日志写入；
//! - 先写同目录临时文件，成功后原子 rename 到目标路径，失败时目标文件不变。

use std::borrow::Cow;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{Local, TimeZone, Utc};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::database::Database;
use crate::error::AppError;
use crate::services::usage_stats::{
    LogFilters, RequestLogCursor, RequestLogDetail, RequestLogExportRow,
};

/// 单次导出的最大行数。改动时同步修改四个语言包里
/// `usage.export.hint` / `usage.export.truncated` 中的 100,000。
pub(crate) const REQUEST_LOG_CSV_MAX_ROWS: u64 = 100_000;

/// 每页行数：一页的 SELECT（含去重 EXISTS）与回填都在一次持锁内完成，
/// 页越小锁占用越短。
pub(crate) const REQUEST_LOG_CSV_PAGE_ROWS: u32 = 1_000;

/// 固定的英文表头（不本地化，便于脚本处理）。
const REQUEST_LOG_CSV_HEADER: [&str; 24] = [
    "request_id",
    "created_at_unix",
    "time_local",
    "app_type",
    "provider",
    "model",
    "request_model",
    "pricing_model",
    "status_code",
    "is_streaming",
    "input_tokens_fresh",
    "input_tokens_raw",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "cost_multiplier",
    "total_cost_usd",
    "unpriced",
    "latency_ms",
    "first_token_ms",
    "duration_ms",
    "data_source",
    "session_id",
    "error_message",
];

const UTF8_BOM: &str = "\u{FEFF}";
const CRLF: &str = "\r\n";

/// 导出结果：写入的数据行数，以及是否因达到上限而截断。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogCsvExport {
    pub rows: u64,
    pub truncated: bool,
}

/// 把一个文本单元格转成 CSV 字段。
///
/// 1. 以 `=`、`+`、`-`、`@`、TAB、CR 开头时前缀 `'`，阻止电子表格把它当公式
///    执行（模型名、供应商名、错误信息都可能来自上游或用户配置）；
/// 2. 含 `,`、`"`、CR、LF 时按 RFC 4180 加引号，内部引号翻倍。
///
/// 数值单元格不经过此函数，因此负数等不会被加前缀。
pub(crate) fn csv_field(s: &str) -> Cow<'_, str> {
    let needs_guard = matches!(s.chars().next(), Some('=' | '+' | '-' | '@' | '\t' | '\r'));
    let needs_quotes = s.contains([',', '"', '\r', '\n']);

    let guarded: Cow<'_, str> = if needs_guard {
        Cow::Owned(format!("'{s}"))
    } else {
        Cow::Borrowed(s)
    };
    if needs_quotes {
        Cow::Owned(format!("\"{}\"", guarded.replace('"', "\"\"")))
    } else {
        guarded
    }
}

/// `isUnpricedUsage`（src/types/usage.ts）的 Rust 版本：2xx、有 token、
/// 成本为 0 且倍率非 0（倍率无法解析视为非 0）。须在成本回填之后判断。
fn is_unpriced(d: &RequestLogDetail) -> bool {
    let has_tokens = d.input_tokens > 0
        || d.output_tokens > 0
        || d.cache_read_tokens > 0
        || d.cache_creation_tokens > 0;
    let zero_cost = Decimal::from_str(&d.total_cost_usd).is_ok_and(|cost| cost.is_zero());
    let zero_multiplier = Decimal::from_str(&d.cost_multiplier).is_ok_and(|m| m.is_zero());
    (200..300).contains(&d.status_code) && has_tokens && zero_cost && !zero_multiplier
}

/// 十进制金额按存储精度原样输出；无法解析时留空，而不是写出错误数字。
fn decimal_cell(raw: &str) -> String {
    Decimal::from_str(raw)
        .map(|value| value.to_string())
        .unwrap_or_default()
}

/// RFC 3339 本地时间；时间戳无法映射到本地时间时留空，不中断导出。
fn time_local_cell(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

fn optional_number_cell(value: Option<u64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

fn write_csv_line<W: Write>(out: &mut W, cells: &[Cow<'_, str>]) -> std::io::Result<()> {
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        out.write_all(cell.as_bytes())?;
    }
    out.write_all(CRLF.as_bytes())
}

/// 可选文本单元格：缺失时为空单元格。
fn optional_text(value: Option<&str>) -> Cow<'_, str> {
    value.map(csv_field).unwrap_or_default()
}

fn write_row<W: Write>(out: &mut W, row: &RequestLogExportRow) -> std::io::Result<()> {
    let d = &row.detail;
    let number = |value: String| Cow::<str>::Owned(value);
    let boolean = |value: bool| Cow::Borrowed(if value { "true" } else { "false" });

    let time_local = time_local_cell(d.created_at);
    let provider = d.provider_name.as_deref().unwrap_or(&d.provider_id);
    let data_source = d.data_source.as_deref().unwrap_or("proxy");

    let cells: [Cow<'_, str>; 24] = [
        csv_field(&d.request_id),
        number(d.created_at.to_string()),
        csv_field(&time_local),
        csv_field(&d.app_type),
        csv_field(provider),
        csv_field(&d.model),
        optional_text(d.request_model.as_deref()),
        optional_text(d.pricing_model.as_deref()),
        number(d.status_code.to_string()),
        boolean(d.is_streaming),
        number(row.input_tokens_fresh.to_string()),
        number(d.input_tokens.to_string()),
        number(d.output_tokens.to_string()),
        number(d.cache_read_tokens.to_string()),
        number(d.cache_creation_tokens.to_string()),
        number(decimal_cell(&d.cost_multiplier)),
        number(decimal_cell(&d.total_cost_usd)),
        boolean(is_unpriced(d)),
        number(d.latency_ms.to_string()),
        number(optional_number_cell(d.first_token_ms)),
        number(optional_number_cell(d.duration_ms)),
        csv_field(data_source),
        optional_text(row.session_id.as_deref()),
        optional_text(d.error_message.as_deref()),
    ];
    write_csv_line(out, &cells)
}

fn csv_write_error(source: std::io::Error) -> AppError {
    AppError::IoContext {
        context: "写入请求日志 CSV 失败".to_string(),
        source,
    }
}

/// 把符合 `filters` 的请求日志（新到旧）写成 CSV。
///
/// - 导出开始时固定快照终点（`end_date` 取与当前时间的较小值），之后新写入的
///   代理日志不会进入本次导出；
/// - 先写 UTF-8 BOM（Excel 正确识别中日文供应商名）和表头，行尾 CRLF；
/// - 至多写 `max_rows` 行，多出一行即标记 `truncated`；
/// - 每页在 [`Database::fetch_request_log_page`] 返回（已释放锁）后再格式化写出。
pub(crate) fn write_request_logs_csv<W: Write>(
    db: &Database,
    filters: &LogFilters,
    out: &mut W,
    max_rows: u64,
    page_rows: u32,
) -> Result<RequestLogCsvExport, AppError> {
    let now = Utc::now().timestamp();
    let mut snapshot = filters.clone();
    snapshot.end_date = Some(snapshot.end_date.unwrap_or(now).min(now));
    let page_rows = page_rows.max(1);

    out.write_all(UTF8_BOM.as_bytes())
        .map_err(csv_write_error)?;
    let header: Vec<Cow<'_, str>> = REQUEST_LOG_CSV_HEADER
        .iter()
        .map(|name| Cow::Borrowed(*name))
        .collect();
    write_csv_line(out, &header).map_err(csv_write_error)?;

    let mut written: u64 = 0;
    let mut truncated = false;
    let mut cursor: Option<RequestLogCursor> = None;

    loop {
        let remaining = max_rows - written;
        // 多取一行用于判断是否截断。
        let limit = u64::from(page_rows).min(remaining.saturating_add(1)) as u32;
        let page = db.fetch_request_log_page(&snapshot, cursor.as_ref(), limit)?;

        for row in &page {
            if written >= max_rows {
                truncated = true;
                break;
            }
            write_row(out, row).map_err(csv_write_error)?;
            written += 1;
        }

        if truncated || page.len() < limit as usize {
            break;
        }
        let Some(last) = page.last() else {
            break;
        };
        cursor = Some(RequestLogCursor {
            created_at: last.detail.created_at,
            request_id: last.detail.request_id.clone(),
        });
    }

    Ok(RequestLogCsvExport {
        rows: written,
        truncated,
    })
}

/// 校验前端传入的保存路径：必须是绝对路径，且扩展名为 `csv`（不区分大小写）。
///
/// 路径从不改写，写入的文件始终就是用户在保存对话框中确认的那个。
pub(crate) fn resolve_csv_export_path(raw: &str) -> Result<PathBuf, AppError> {
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(AppError::InvalidInput(format!(
            "CSV 导出路径必须是绝对路径: {raw}"
        )));
    }
    let is_csv = path.file_name().is_some()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"));
    if !is_csv {
        return Err(AppError::InvalidInput(format!(
            "CSV 导出文件名必须以 .csv 结尾: {raw}"
        )));
    }
    Ok(path)
}

/// 导出到 `path`：先写同目录临时文件，完整写入并 flush 成功后再 rename 覆盖。
/// 任一步失败时临时文件被删除，已存在的目标文件保持不变。
pub(crate) fn export_request_logs_csv_to_path(
    db: &Database,
    filters: &LogFilters,
    path: &Path,
) -> Result<RequestLogCsvExport, AppError> {
    export_request_logs_csv_to_path_with(
        db,
        filters,
        path,
        REQUEST_LOG_CSV_MAX_ROWS,
        REQUEST_LOG_CSV_PAGE_ROWS,
    )
}

fn export_request_logs_csv_to_path_with(
    db: &Database,
    filters: &LogFilters,
    path: &Path,
    max_rows: u64,
    page_rows: u32,
) -> Result<RequestLogCsvExport, AppError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| {
            AppError::InvalidInput(format!("CSV 导出路径缺少目录: {}", path.display()))
        })?;

    let temp = tempfile::Builder::new()
        .prefix(".cc-switch-requests-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|e| AppError::io(parent, e))?;

    let mut writer = BufWriter::new(temp);
    let result = write_request_logs_csv(db, filters, &mut writer, max_rows, page_rows)?;
    // 显式 into_inner 以传播最终 flush 的错误（drop 时的 flush 错误会被吞掉）。
    let temp = writer
        .into_inner()
        .map_err(|e| AppError::io(path, e.into_error()))?;
    temp.persist(path)
        .map_err(|e| AppError::io(path, e.error))?;

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::lock_conn;
    use crate::services::usage_stats::PaginatedLogs;
    use rusqlite::{params, Connection};
    use std::collections::BTreeSet;

    /// 测试用插入：可指定 session_id、input_token_semantics、倍率与数据源。
    struct LogRow<'a> {
        request_id: &'a str,
        app_type: &'a str,
        provider_id: &'a str,
        model: &'a str,
        data_source: &'a str,
        created_at: i64,
        input_tokens: i64,
        output_tokens: i64,
        cache_read_tokens: i64,
        status_code: i64,
        total_cost_usd: &'a str,
        cost_multiplier: &'a str,
        session_id: Option<&'a str>,
        input_token_semantics: i64,
        error_message: Option<&'a str>,
    }

    impl Default for LogRow<'_> {
        fn default() -> Self {
            Self {
                request_id: "req",
                app_type: "claude",
                provider_id: "p1",
                model: "claude-sonnet-4-5",
                data_source: "proxy",
                created_at: 1_700_000_000,
                input_tokens: 100,
                output_tokens: 10,
                cache_read_tokens: 0,
                status_code: 200,
                total_cost_usd: "0.01",
                cost_multiplier: "1",
                session_id: None,
                input_token_semantics: 0,
                error_message: None,
            }
        }
    }

    fn insert(conn: &Connection, row: LogRow<'_>) -> Result<(), AppError> {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, cost_multiplier,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, first_token_ms, status_code, error_message,
                created_at, data_source, session_id, input_token_semantics
            ) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, 0, '0', '0', '0', '0',
                      ?9, 1200, 300, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                row.request_id,
                row.provider_id,
                row.app_type,
                row.model,
                row.cost_multiplier,
                row.input_tokens,
                row.output_tokens,
                row.cache_read_tokens,
                row.total_cost_usd,
                row.status_code,
                row.error_message,
                row.created_at,
                row.data_source,
                row.session_id,
                row.input_token_semantics,
            ],
        )?;
        Ok(())
    }

    fn insert_provider(conn: &Connection, id: &str, app_type: &str, name: &str) {
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES (?1, ?2, ?3, '{}')",
            params![id, app_type, name],
        )
        .expect("insert provider");
    }

    struct Csv {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    }

    impl Csv {
        fn column(&self, name: &str) -> usize {
            self.header
                .iter()
                .position(|h| h == name)
                .unwrap_or_else(|| panic!("missing column {name}"))
        }

        fn value(&self, request_id: &str, name: &str) -> String {
            let id_col = self.column("request_id");
            let col = self.column(name);
            self.rows
                .iter()
                .find(|row| row[id_col] == request_id)
                .unwrap_or_else(|| panic!("missing row {request_id}"))[col]
                .clone()
        }

        fn ids(&self) -> Vec<String> {
            let id_col = self.column("request_id");
            self.rows.iter().map(|row| row[id_col].clone()).collect()
        }
    }

    /// 解析测试 CSV：夹具字段内不含逗号/换行，可直接按 CRLF 与逗号切分。
    fn parse(bytes: &[u8]) -> Csv {
        let text = std::str::from_utf8(bytes).expect("utf-8");
        let text = text.strip_prefix(UTF8_BOM).expect("starts with BOM");
        assert!(text.ends_with(CRLF), "every line ends with CRLF");
        let mut lines = text.split(CRLF).filter(|line| !line.is_empty());
        let header = lines
            .next()
            .expect("header")
            .split(',')
            .map(str::to_string)
            .collect::<Vec<_>>();
        let rows = lines
            .map(|line| line.split(',').map(str::to_string).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        for row in &rows {
            assert_eq!(row.len(), header.len(), "row width matches header");
        }
        Csv { header, rows }
    }

    fn export(
        db: &Database,
        filters: &LogFilters,
        max_rows: u64,
        page_rows: u32,
    ) -> (Csv, RequestLogCsvExport) {
        let mut out = Vec::new();
        let result =
            write_request_logs_csv(db, filters, &mut out, max_rows, page_rows).expect("export");
        (parse(&out), result)
    }

    fn all_table_pages(db: &Database, filters: &LogFilters) -> (Vec<String>, u32) {
        let mut ids = Vec::new();
        let mut page = 0;
        loop {
            let PaginatedLogs { data, total, .. } =
                db.get_request_logs(filters, page, 2).expect("table page");
            if data.is_empty() {
                return (ids, total);
            }
            ids.extend(data.into_iter().map(|row| row.request_id));
            page += 1;
        }
    }

    #[test]
    fn csv_field_quotes_commas_quotes_and_newlines() {
        assert_eq!(csv_field("plain"), "plain");
        assert!(matches!(csv_field("plain"), Cow::Borrowed(_)));
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("l1\nl2"), "\"l1\nl2\"");
        assert_eq!(csv_field("l1\r\nl2"), "\"l1\r\nl2\"");
        assert_eq!(csv_field(""), "");
    }

    #[test]
    fn csv_field_neutralizes_formula_prefixes() {
        assert_eq!(csv_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_field("+1"), "'+1");
        assert_eq!(csv_field("-1"), "'-1");
        assert_eq!(csv_field("@x"), "'@x");
        assert_eq!(csv_field("\tx"), "'\tx");
        assert_eq!(csv_field("\rx"), "\"'\rx\"");
        assert_eq!(csv_field("a=b"), "a=b");
    }

    #[test]
    fn export_writes_bom_header_and_crlf() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                LogRow {
                    request_id: "r1",
                    ..Default::default()
                },
            )?;
        }

        let mut out = Vec::new();
        let result = write_request_logs_csv(&db, &LogFilters::default(), &mut out, 10, 5)?;
        assert_eq!(
            result,
            RequestLogCsvExport {
                rows: 1,
                truncated: false
            }
        );
        let text = String::from_utf8(out).expect("utf-8");
        assert!(text.starts_with('\u{FEFF}'));
        let body = text.trim_start_matches('\u{FEFF}');
        let lines: Vec<&str> = body.split("\r\n").collect();
        assert_eq!(lines.len(), 3, "header, one row, trailing empty: {lines:?}");
        assert_eq!(lines[0], REQUEST_LOG_CSV_HEADER.join(","));
        assert_eq!(REQUEST_LOG_CSV_HEADER.len(), 24);
        assert!(lines[1].starts_with("r1,"));
        assert_eq!(lines[2], "");
        assert!(
            !body.replace("\r\n", "").contains('\n'),
            "no bare LF line ends"
        );

        // 无匹配行：只有 BOM 与表头。
        let mut out = Vec::new();
        let result = write_request_logs_csv(
            &db,
            &LogFilters {
                model: Some("no-such-model".to_string()),
                ..Default::default()
            },
            &mut out,
            10,
            5,
        )?;
        assert_eq!(
            result,
            RequestLogCsvExport {
                rows: 0,
                truncated: false
            }
        );
        let expected = format!("\u{FEFF}{}\r\n", REQUEST_LOG_CSV_HEADER.join(","));
        assert_eq!(String::from_utf8(out).expect("utf-8"), expected);

        Ok(())
    }

    #[test]
    fn export_matches_paged_request_logs_for_each_filter() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tie = 1_700_000_500;
        {
            let conn = lock_conn!(db.conn);
            insert_provider(&conn, "p1", "claude", "Relay One");
            insert_provider(&conn, "p2", "codex", "Relay Two");
            // 三行同秒（tie），验证同秒排序与 keyset 翻页。
            for (id, status) in [("tie-a", 200), ("tie-b", 500), ("tie-c", 429)] {
                insert(
                    &conn,
                    LogRow {
                        request_id: id,
                        created_at: tie,
                        status_code: status,
                        ..Default::default()
                    },
                )?;
            }
            insert(
                &conn,
                LogRow {
                    request_id: "desktop",
                    app_type: "claude-desktop",
                    provider_id: "p-desktop",
                    model: "claude-opus-4-8",
                    created_at: tie - 100,
                    ..Default::default()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "codex-1",
                    app_type: "codex",
                    provider_id: "p2",
                    model: "gpt-5.5",
                    created_at: tie + 100,
                    input_tokens: 777,
                    ..Default::default()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "old",
                    created_at: tie - 10_000,
                    status_code: 404,
                    ..Default::default()
                },
            )?;
            // 与 tie-a 指纹相同的会话行：被代理行去重隐藏。
            insert(
                &conn,
                LogRow {
                    request_id: "session-dup",
                    provider_id: "_session",
                    data_source: "session_log",
                    created_at: tie + 5,
                    session_id: Some("s-1"),
                    ..Default::default()
                },
            )?;
            // 不匹配任何代理行的会话行：保留。
            insert(
                &conn,
                LogRow {
                    request_id: "session-own",
                    provider_id: "_session",
                    data_source: "session_log",
                    created_at: tie + 50,
                    input_tokens: 4242,
                    session_id: Some("s-2"),
                    ..Default::default()
                },
            )?;
        }

        let filters = [
            LogFilters::default(),
            LogFilters {
                app_type: Some("claude".to_string()),
                ..Default::default()
            },
            LogFilters {
                provider_name: Some("Relay One".to_string()),
                ..Default::default()
            },
            LogFilters {
                model: Some("gpt-5.5".to_string()),
                ..Default::default()
            },
            LogFilters {
                status_code: Some(500),
                ..Default::default()
            },
            LogFilters {
                status_class: Some("error".to_string()),
                ..Default::default()
            },
            LogFilters {
                start_date: Some(tie - 100),
                end_date: Some(tie),
                ..Default::default()
            },
        ];

        for filter in &filters {
            let (csv, result) = export(&db, filter, 1_000, 2);
            let (table_ids, total) = all_table_pages(&db, filter);
            let csv_ids = csv.ids();
            assert_eq!(
                csv_ids, table_ids,
                "same rows in the same order: {filter:?}"
            );
            assert_eq!(csv.rows.len() as u32, total, "row count equals total");
            assert_eq!(result.rows, u64::from(total));
            assert!(!result.truncated);
            assert!(!csv_ids.contains(&"session-dup".to_string()));
        }

        // 无筛选：顺序为 (created_at DESC, request_id DESC)，含 desktop 行。
        let (csv, _) = export(&db, &LogFilters::default(), 1_000, 2);
        assert_eq!(
            csv.ids(),
            vec![
                "codex-1",
                "session-own",
                "tie-c",
                "tie-b",
                "tie-a",
                "desktop",
                "old"
            ]
        );
        // claude 过滤包含 desktop 行，且 app_type 保持原值。
        let (csv, _) = export(
            &db,
            &LogFilters {
                app_type: Some("claude".to_string()),
                ..Default::default()
            },
            1_000,
            2,
        );
        assert!(csv.ids().contains(&"desktop".to_string()));
        assert_eq!(csv.value("desktop", "app_type"), "claude-desktop");
        // provider 为展示名；会话占位与未知 provider 回落到可读名 / provider_id。
        let (csv, _) = export(&db, &LogFilters::default(), 1_000, 2);
        assert_eq!(csv.value("tie-a", "provider"), "Relay One");
        assert_eq!(csv.value("session-own", "provider"), "Claude (Session)");
        assert_eq!(csv.value("desktop", "provider"), "p-desktop");
        assert_eq!(csv.value("session-own", "session_id"), "s-2");
        assert_eq!(csv.value("session-own", "data_source"), "session_log");
        assert_eq!(csv.value("tie-a", "session_id"), "");
        assert_eq!(csv.value("tie-a", "data_source"), "proxy");

        Ok(())
    }

    #[test]
    fn export_costs_match_table_after_backfill() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                LogRow {
                    request_id: "codex-gpt-5-5-zero-cost",
                    app_type: "codex",
                    provider_id: "_codex_session",
                    model: "gpt-5.5",
                    data_source: "codex_session",
                    input_tokens: 1_000_000,
                    output_tokens: 1_000_000,
                    total_cost_usd: "0",
                    ..Default::default()
                },
            )?;
        }

        let (csv, _) = export(&db, &LogFilters::default(), 10, 5);
        let exported = csv.value("codex-gpt-5-5-zero-cost", "total_cost_usd");
        assert_eq!(exported, "35.000000");
        assert_eq!(csv.value("codex-gpt-5-5-zero-cost", "unpriced"), "false");

        // 已回填落库。
        {
            let conn = lock_conn!(db.conn);
            let stored: String = conn.query_row(
                "SELECT total_cost_usd FROM proxy_request_logs
                 WHERE request_id = 'codex-gpt-5-5-zero-cost'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(stored, "35.000000");
        }

        let table = db.get_request_logs(&LogFilters::default(), 0, 20)?;
        let table_cost = Decimal::from_str(&table.data[0].total_cost_usd).expect("decimal");
        assert_eq!(Decimal::from_str(&exported).expect("decimal"), table_cost);

        Ok(())
    }

    #[test]
    fn export_marks_unpriced_rows_like_the_table() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            let base = || LogRow {
                model: "my-local-llm",
                total_cost_usd: "0",
                ..Default::default()
            };
            insert(
                &conn,
                LogRow {
                    request_id: "unpriced",
                    created_at: 1,
                    ..base()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "zero-multiplier",
                    created_at: 2,
                    cost_multiplier: "0",
                    ..base()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "server-error",
                    created_at: 3,
                    status_code: 500,
                    ..base()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "no-tokens",
                    created_at: 4,
                    input_tokens: 0,
                    output_tokens: 0,
                    ..base()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "priced",
                    created_at: 5,
                    total_cost_usd: "0.25",
                    ..base()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "bad-multiplier",
                    created_at: 6,
                    cost_multiplier: "n/a",
                    ..base()
                },
            )?;
        }

        let (csv, _) = export(&db, &LogFilters::default(), 10, 5);
        assert_eq!(csv.value("unpriced", "unpriced"), "true");
        assert_eq!(csv.value("zero-multiplier", "unpriced"), "false");
        assert_eq!(csv.value("server-error", "unpriced"), "false");
        assert_eq!(csv.value("no-tokens", "unpriced"), "false");
        assert_eq!(csv.value("priced", "unpriced"), "false");
        // 无法解析的倍率视为非 0（与 isUnpricedUsage 一致），单元格留空。
        assert_eq!(csv.value("bad-multiplier", "unpriced"), "true");
        assert_eq!(csv.value("bad-multiplier", "cost_multiplier"), "");
        assert_eq!(csv.value("priced", "total_cost_usd"), "0.25");
        assert_eq!(csv.value("unpriced", "cost_multiplier"), "1");

        Ok(())
    }

    #[test]
    fn export_writes_fresh_and_raw_input_tokens() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                LogRow {
                    request_id: "codex-legacy",
                    app_type: "codex",
                    model: "gpt-5.5",
                    input_tokens: 1000,
                    cache_read_tokens: 300,
                    created_at: 1,
                    ..Default::default()
                },
            )?;
            insert(
                &conn,
                LogRow {
                    request_id: "claude-row",
                    input_tokens: 1000,
                    cache_read_tokens: 300,
                    created_at: 2,
                    ..Default::default()
                },
            )?;
        }

        let (csv, _) = export(&db, &LogFilters::default(), 10, 5);
        assert_eq!(csv.value("codex-legacy", "input_tokens_fresh"), "700");
        assert_eq!(csv.value("codex-legacy", "input_tokens_raw"), "1000");
        assert_eq!(csv.value("claude-row", "input_tokens_fresh"), "1000");
        assert_eq!(csv.value("claude-row", "input_tokens_raw"), "1000");
        assert_eq!(csv.value("claude-row", "cache_read_tokens"), "300");

        Ok(())
    }

    #[test]
    fn export_truncates_at_max_rows() -> Result<(), AppError> {
        for page_rows in [1, 5] {
            let db = Database::memory()?;
            {
                let conn = lock_conn!(db.conn);
                for (i, id) in ["r1", "r2"].iter().enumerate() {
                    insert(
                        &conn,
                        LogRow {
                            request_id: id,
                            created_at: 10 + i as i64,
                            ..Default::default()
                        },
                    )?;
                }
            }

            let (csv, result) = export(&db, &LogFilters::default(), 2, page_rows);
            assert_eq!(csv.rows.len(), 2, "page_rows={page_rows}");
            assert_eq!(
                result,
                RequestLogCsvExport {
                    rows: 2,
                    truncated: false
                },
                "exactly max_rows matching rows, page_rows={page_rows}"
            );

            {
                let conn = lock_conn!(db.conn);
                insert(
                    &conn,
                    LogRow {
                        request_id: "r0",
                        created_at: 5,
                        ..Default::default()
                    },
                )?;
            }

            let (csv, result) = export(&db, &LogFilters::default(), 2, page_rows);
            assert_eq!(csv.ids(), vec!["r2", "r1"], "page_rows={page_rows}");
            assert_eq!(
                result,
                RequestLogCsvExport {
                    rows: 2,
                    truncated: true
                },
                "one row beyond max_rows, page_rows={page_rows}"
            );
        }
        Ok(())
    }

    /// 每次写入时都断言数据库锁空闲：写出发生在页读取（持锁）之外。
    struct LockProbeWriter<'a> {
        db: &'a Database,
        bytes: Vec<u8>,
        writes: usize,
    }

    impl Write for LockProbeWriter<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            assert!(
                self.db.conn.try_lock().is_ok(),
                "CSV output must never be written while the DB lock is held"
            );
            self.writes += 1;
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn export_never_writes_while_holding_db_lock() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            for i in 0..7 {
                insert(
                    &conn,
                    LogRow {
                        request_id: &format!("r{i}"),
                        created_at: 100 + i,
                        model: "my-local-llm",
                        total_cost_usd: "0",
                        ..Default::default()
                    },
                )?;
            }
        }

        let mut probe = LockProbeWriter {
            db: &db,
            bytes: Vec::new(),
            writes: 0,
        };
        let result = write_request_logs_csv(&db, &LogFilters::default(), &mut probe, 100, 2)?;
        assert_eq!(result.rows, 7);
        assert!(probe.writes > 7, "the probe saw every write");
        assert_eq!(parse(&probe.bytes).rows.len(), 7);

        Ok(())
    }

    #[test]
    fn export_time_local_matches_unix_timestamp() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                LogRow {
                    request_id: "t1",
                    created_at: 1_765_000_123,
                    ..Default::default()
                },
            )?;
        }

        let (csv, _) = export(&db, &LogFilters::default(), 10, 5);
        assert_eq!(csv.value("t1", "created_at_unix"), "1765000123");
        let parsed = chrono::DateTime::parse_from_rfc3339(&csv.value("t1", "time_local"))
            .expect("time_local is RFC 3339");
        assert_eq!(parsed.timestamp(), 1_765_000_123);

        Ok(())
    }

    #[test]
    fn export_formats_optional_and_text_cells() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                LogRow {
                    request_id: "failed",
                    status_code: 502,
                    model: "=cmd",
                    error_message: Some("upstream: timeout"),
                    ..Default::default()
                },
            )?;
        }

        let (csv, _) = export(&db, &LogFilters::default(), 10, 5);
        assert_eq!(csv.value("failed", "model"), "'=cmd");
        assert_eq!(csv.value("failed", "error_message"), "upstream: timeout");
        assert_eq!(csv.value("failed", "is_streaming"), "false");
        assert_eq!(csv.value("failed", "status_code"), "502");
        assert_eq!(csv.value("failed", "first_token_ms"), "300");
        assert_eq!(csv.value("failed", "duration_ms"), "");
        assert_eq!(csv.value("failed", "pricing_model"), "");
        assert_eq!(csv.value("failed", "latency_ms"), "1200");

        Ok(())
    }

    #[test]
    fn export_rejects_unknown_status_class() -> Result<(), AppError> {
        let db = Database::memory()?;
        let mut out = Vec::new();
        let result = write_request_logs_csv(
            &db,
            &LogFilters {
                status_class: Some("bogus".to_string()),
                ..Default::default()
            },
            &mut out,
            10,
            5,
        );
        assert!(matches!(result, Err(AppError::InvalidInput(_))));
        Ok(())
    }

    #[test]
    fn resolve_csv_export_path_rules() {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in ["a.csv", "a.CSV", "report.Csv"] {
            let raw = dir.path().join(name);
            let raw = raw.to_str().expect("utf-8 path");
            assert_eq!(
                resolve_csv_export_path(raw).expect("accepted"),
                PathBuf::from(raw)
            );
        }
        for name in ["a", "a.txt", ".csv", "a.csv.txt"] {
            let raw = dir.path().join(name);
            let raw = raw.to_str().expect("utf-8 path");
            assert!(
                matches!(resolve_csv_export_path(raw), Err(AppError::InvalidInput(_))),
                "{name} must be rejected"
            );
        }
        assert!(matches!(
            resolve_csv_export_path("a.csv"),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            resolve_csv_export_path(""),
            Err(AppError::InvalidInput(_))
        ));
    }

    fn dir_entries(dir: &Path) -> BTreeSet<String> {
        std::fs::read_dir(dir)
            .expect("read_dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn export_to_path_writes_atomically_and_leaves_no_temp_file() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            insert(
                &conn,
                LogRow {
                    request_id: "r1",
                    ..Default::default()
                },
            )?;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("requests.csv");

        // 新目标文件。
        let result = export_request_logs_csv_to_path(&db, &LogFilters::default(), &target)?;
        assert_eq!(result.rows, 1);
        assert_eq!(
            dir_entries(dir.path()),
            BTreeSet::from(["requests.csv".to_string()])
        );
        let csv = parse(&std::fs::read(&target).expect("read target"));
        assert_eq!(csv.ids(), vec!["r1"]);

        // 覆盖已有文件。
        std::fs::write(&target, "old content").expect("seed target");
        export_request_logs_csv_to_path(&db, &LogFilters::default(), &target)?;
        let csv = parse(&std::fs::read(&target).expect("read target"));
        assert_eq!(csv.ids(), vec!["r1"]);
        assert_eq!(
            dir_entries(dir.path()),
            BTreeSet::from(["requests.csv".to_string()])
        );

        // 写入中途失败：已有目标保持不变，且不残留临时文件。
        std::fs::write(&target, "keep me").expect("seed target");
        let failing = LogFilters {
            status_class: Some("bogus".to_string()),
            ..Default::default()
        };
        assert!(export_request_logs_csv_to_path(&db, &failing, &target).is_err());
        assert_eq!(std::fs::read_to_string(&target).expect("read"), "keep me");
        assert_eq!(
            dir_entries(dir.path()),
            BTreeSet::from(["requests.csv".to_string()])
        );

        // 父目录不存在：返回错误，不创建任何文件。
        let missing = dir.path().join("missing").join("requests.csv");
        assert!(export_request_logs_csv_to_path(&db, &LogFilters::default(), &missing).is_err());
        assert!(!missing.exists());
        assert_eq!(std::fs::read_to_string(&target).expect("read"), "keep me");

        Ok(())
    }

    #[test]
    fn export_to_path_respects_row_cap() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            for i in 0..3 {
                insert(
                    &conn,
                    LogRow {
                        request_id: &format!("r{i}"),
                        created_at: 10 + i,
                        ..Default::default()
                    },
                )?;
            }
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("capped.csv");
        let result =
            export_request_logs_csv_to_path_with(&db, &LogFilters::default(), &target, 2, 1)?;
        assert_eq!(
            result,
            RequestLogCsvExport {
                rows: 2,
                truncated: true
            }
        );
        let csv = parse(&std::fs::read(&target).expect("read target"));
        assert_eq!(csv.ids(), vec!["r2", "r1"]);

        // IPC 返回值形状：{ rows, truncated }。
        assert_eq!(
            serde_json::to_value(result).expect("json"),
            serde_json::json!({ "rows": 2, "truncated": true })
        );

        Ok(())
    }
}

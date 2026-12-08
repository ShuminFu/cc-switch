//! 使用统计服务
//!
//! 提供使用量数据的聚合查询功能

use crate::database::{local_midnight_ts, lock_conn, Database};
use crate::error::AppError;
use crate::proxy::usage::calculator::{CostBreakdown, ModelPricing};
use crate::services::sql_helpers::{billable_input_tokens, fresh_input_sql};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

/// 使用量汇总
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub total_requests: u64,
    pub total_cost: String,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cache_creation_tokens: u64,
    pub total_cache_read_tokens: u64,
    pub success_rate: f32,
    /// input + output + cache_creation + cache_read — the total tokens
    /// actually processed by the model (including cache hits). Used as the
    /// headline "real consumption" number in the usage hero.
    pub real_total_tokens: u64,
    /// cache_read / (input + cache_creation + cache_read). Range 0.0–1.0.
    /// Reported as a fraction; multiply by 100 in UI for percentage display.
    pub cache_hit_rate: f64,
}

/// Per-app-type usage summary used by the dashboard breakdown rail.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummaryByApp {
    pub app_type: String,
    pub summary: UsageSummary,
}

/// Helper: compute (real_total, hit_rate) from the four token counters.
/// All inputs must already be cache-normalized (i.e. input excludes cache).
fn derive_real_total_and_hit_rate(
    fresh_input: u64,
    output: u64,
    cache_creation: u64,
    cache_read: u64,
) -> (u64, f64) {
    let real_total = fresh_input + output + cache_creation + cache_read;
    let cacheable_input = fresh_input + cache_creation + cache_read;
    let hit_rate = if cacheable_input > 0 {
        cache_read as f64 / cacheable_input as f64
    } else {
        0.0
    };
    (real_total, hit_rate)
}

/// 每日统计
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStats {
    pub date: String,
    pub request_count: u64,
    pub total_cost: String,
    pub total_tokens: u64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cache_creation_tokens: u64,
    pub total_cache_read_tokens: u64,
}

/// 趋势桶的累加值。多行（越界钳位到末桶的明细行、同日的明细与 rollup 行）
/// 落入同一桶时必须相加而不是覆盖，成本保持 f64 直到输出时才格式化。
#[derive(Debug, Default, Clone)]
struct TrendBucket {
    request_count: u64,
    total_cost: f64,
    total_tokens: u64,
    total_input_tokens: u64,
    total_output_tokens: u64,
    total_cache_creation_tokens: u64,
    total_cache_read_tokens: u64,
}

impl TrendBucket {
    /// 读取趋势聚合行的第 1..=7 列（第 0 列是桶键）：
    /// request_count, total_cost, total_tokens, input, output, cache_creation, cache_read。
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            request_count: row.get::<_, i64>(1)? as u64,
            total_cost: row.get::<_, f64>(2)?,
            total_tokens: row.get::<_, i64>(3)? as u64,
            total_input_tokens: row.get::<_, i64>(4)? as u64,
            total_output_tokens: row.get::<_, i64>(5)? as u64,
            total_cache_creation_tokens: row.get::<_, i64>(6)? as u64,
            total_cache_read_tokens: row.get::<_, i64>(7)? as u64,
        })
    }

    fn add(&mut self, other: &TrendBucket) {
        self.request_count += other.request_count;
        self.total_cost += other.total_cost;
        self.total_tokens += other.total_tokens;
        self.total_input_tokens += other.total_input_tokens;
        self.total_output_tokens += other.total_output_tokens;
        self.total_cache_creation_tokens += other.total_cache_creation_tokens;
        self.total_cache_read_tokens += other.total_cache_read_tokens;
    }

    fn into_daily_stats(self, date: String) -> DailyStats {
        DailyStats {
            date,
            request_count: self.request_count,
            total_cost: format!("{:.6}", self.total_cost),
            total_tokens: self.total_tokens,
            total_input_tokens: self.total_input_tokens,
            total_output_tokens: self.total_output_tokens,
            total_cache_creation_tokens: self.total_cache_creation_tokens,
            total_cache_read_tokens: self.total_cache_read_tokens,
        }
    }
}

/// Provider 统计
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStats {
    pub provider_id: String,
    pub provider_name: String,
    pub request_count: u64,
    pub total_tokens: u64,
    pub total_cost: String,
    pub success_rate: f32,
    pub avg_latency_ms: u64,
}

/// 模型统计
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStats {
    pub model: String,
    pub request_count: u64,
    pub total_tokens: u64,
    pub total_cost: String,
    pub avg_cost_per_request: String,
}

/// 请求日志过滤器
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFilters {
    pub app_type: Option<String>,
    pub provider_name: Option<String>,
    pub model: Option<String>,
    pub status_code: Option<u16>,
    /// 状态码类别：`success`（2xx）、`error`（非 2xx）、`client_error`（4xx）、
    /// `server_error`（>= 500）。其他值会被拒绝。
    pub status_class: Option<String>,
    /// 在 request_id / model / request_model / error_message 中做不区分大小写的
    /// 字面子串搜索（`%` 与 `_` 不是通配符）。
    pub search: Option<String>,
    pub start_date: Option<i64>,
    pub end_date: Option<i64>,
}

/// 搜索词的最大长度（字符数）。
const LOG_SEARCH_MAX_CHARS: usize = 200;

/// 状态码类别到 SQL 条件的白名单映射。
fn status_class_condition(class: &str) -> Result<&'static str, AppError> {
    match class {
        "success" => Ok("l.status_code BETWEEN 200 AND 299"),
        "error" => Ok("(l.status_code < 200 OR l.status_code >= 300)"),
        "client_error" => Ok("l.status_code BETWEEN 400 AND 499"),
        "server_error" => Ok("l.status_code >= 500"),
        other => Err(AppError::InvalidInput(format!(
            "unknown status class: {other}"
        ))),
    }
}

/// 转义 LIKE 通配符，配合 `ESCAPE '\'` 使用，让 `%` / `_` / `\` 按字面匹配。
fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// 把请求日志搜索词变成 `%term%` LIKE 模式；空白搜索词返回 None（不过滤）。
fn log_search_pattern(search: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(term) = search.map(str::trim).filter(|term| !term.is_empty()) else {
        return Ok(None);
    };
    if term.chars().count() > LOG_SEARCH_MAX_CHARS {
        return Err(AppError::InvalidInput(format!(
            "search term is longer than {LOG_SEARCH_MAX_CHARS} characters"
        )));
    }
    Ok(Some(format!("%{}%", escape_like(term))))
}

/// 分页请求日志响应
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedLogs {
    pub data: Vec<RequestLogDetail>,
    pub total: u32,
    pub page: u32,
    pub page_size: u32,
}

/// 请求日志详情
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLogDetail {
    pub request_id: String,
    pub provider_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_name: Option<String>,
    pub app_type: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_model: Option<String>,
    pub cost_multiplier: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_creation_tokens: u32,
    /// Internal storage semantics; omitted from the UI/API payload.
    #[serde(skip)]
    pub input_token_semantics: i64,
    pub input_cost_usd: String,
    pub output_cost_usd: String,
    pub cache_read_cost_usd: String,
    pub cache_creation_cost_usd: String,
    pub total_cost_usd: String,
    pub is_streaming: bool,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub status_code: u16,
    pub error_message: Option<String>,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_source: Option<String>,
    /// 写入时实际用于计价的模型名。None = v11 前的历史行，"" = 未计价的错误行。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing_model: Option<String>,
}

/// 把 26 列的查询结果映射为 `RequestLogDetail`。
///
/// 调用方的 SELECT **必须**按以下顺序返回 26 列：
/// `request_id, provider_id, provider_name, app_type, model, request_model,
///  cost_multiplier, input_tokens, output_tokens, cache_read_tokens,
///  cache_creation_tokens, input_cost_usd, output_cost_usd, cache_read_cost_usd,
///  cache_creation_cost_usd, total_cost_usd, is_streaming, latency_ms,
///  first_token_ms, duration_ms, status_code, error_message, created_at,
///  data_source, pricing_model, input_token_semantics`
///
/// 不需要 provider_name 时（如 backfill）SELECT `NULL AS provider_name` 占位即可。
fn row_to_request_log_detail(row: &rusqlite::Row<'_>) -> rusqlite::Result<RequestLogDetail> {
    Ok(RequestLogDetail {
        request_id: row.get(0)?,
        provider_id: row.get(1)?,
        provider_name: row.get(2)?,
        app_type: row.get(3)?,
        model: row.get(4)?,
        request_model: row.get(5)?,
        cost_multiplier: row
            .get::<_, Option<String>>(6)?
            .unwrap_or_else(|| "1".to_string()),
        input_tokens: row.get::<_, i64>(7)? as u32,
        output_tokens: row.get::<_, i64>(8)? as u32,
        cache_read_tokens: row.get::<_, i64>(9)? as u32,
        cache_creation_tokens: row.get::<_, i64>(10)? as u32,
        input_cost_usd: row.get(11)?,
        output_cost_usd: row.get(12)?,
        cache_read_cost_usd: row.get(13)?,
        cache_creation_cost_usd: row.get(14)?,
        total_cost_usd: row.get(15)?,
        is_streaming: row.get::<_, i64>(16)? != 0,
        latency_ms: row.get::<_, i64>(17)? as u64,
        first_token_ms: row.get::<_, Option<i64>>(18)?.map(|v| v as u64),
        duration_ms: row.get::<_, Option<i64>>(19)?.map(|v| v as u64),
        status_code: row.get::<_, i64>(20)? as u16,
        error_message: row.get(21)?,
        created_at: row.get(22)?,
        data_source: row.get(23)?,
        pricing_model: row.get(24)?,
        input_token_semantics: row.get::<_, i64>(25)?,
    })
}

/// SQL fragment: resolve provider_name with fallback for session-based entries.
/// Session logs use placeholder provider_ids (e.g., `_session`, `_<app>_session`)
/// that don't exist in the providers table — the CASE expression below is the
/// authoritative mapping from placeholder to readable name.
fn provider_name_coalesce(log_alias: &str, provider_alias: &str) -> String {
    format!(
        "COALESCE({provider_alias}.name, CASE {log_alias}.provider_id \
         WHEN '_session' THEN 'Claude (Session)' \
         WHEN '_codex_session' THEN 'Codex (Session)' \
         WHEN '_gemini_session' THEN 'Gemini (Session)' \
         WHEN '_opencode_session' THEN 'OpenCode (Session)' \
         ELSE {log_alias}.provider_id END)"
    )
}

pub(crate) const SESSION_PROXY_DEDUP_WINDOW_SECONDS: i64 = 10 * 60;

/// SQL 片段：把指定别名的 `data_source` 包成 COALESCE，NULL 视作 'proxy'。
///
/// 防御 schema v9 之前可能写入的 NULL data_source 行（见
/// `tests::create_legacy_nullable_logs_table`）。所有用到 data_source 的查询
/// 都应通过此 helper 生成片段，避免遗漏。
fn data_source_expr(log_alias: &str) -> String {
    format!("COALESCE({log_alias}.data_source, 'proxy')")
}

/// SQL 标量表达式：把 Claude Desktop 网关的 `claude-desktop` app_type 在“展示口径”
/// 上折叠进 `claude`，其余 app_type 原样返回。
///
/// 背景：Desktop 网关流量在记账层按各自入口写为 `app_type='claude-desktop'`，
/// 以保留路由接管的账单审计精度（不要回退这一点）。但 Dashboard 把它当作
/// Claude Code 呈现——它本质就是跑在 Desktop 壳里的内嵌 Claude Code 运行时，
/// 且 Desktop 聊天用量永远不经过本软件，单列只会让用户误以为是“桌面版全部用量”。
///
/// 用法：把任一参与“按应用筛选/分组”的 `app_type` 列包进此表达式即可，
/// 这样 `= 'claude'` 过滤会同时命中 `claude-desktop`、`GROUP BY` 会把两者合并，
/// 而不改动任何已存储的行（详情面板仍读原始 `app_type`）。
///
/// 注意：包裹后该列上的索引在此比较中失效，但这些都是已带时间过滤的聚合扫描，
/// app_type 本就不是主访问路径，可接受。仅用于读侧；去重匹配（`has_matching_
/// proxy_usage_log`）与供应商花费概览（`get_provider_spend_overview`）必须保留原始精确比较。
fn folded_app_type_sql(column: &str) -> String {
    format!("CASE WHEN {column} = 'claude-desktop' THEN 'claude' ELSE {column} END")
}

/// SQL 片段：把日志/汇总行 LEFT JOIN 到 providers 表以取得供应商名称。
/// `proxy_request_logs` 与 `usage_daily_rollups` 的 (provider_id, app_type)
/// 形状相同，两者皆可作为 `log_alias`。providers 主键即 (id, app_type)，
/// 连接至多 1:1，不会放大行数。
fn providers_join(log_alias: &str, provider_alias: &str) -> String {
    format!(
        "LEFT JOIN providers {provider_alias} \
         ON {log_alias}.provider_id = {provider_alias}.id \
         AND {log_alias}.app_type = {provider_alias}.app_type"
    )
}

/// SQL 标量表达式：行的「有效计价模型」—— pricing_model 非空优先，NULL/'' 回落
/// model。这是 `get_model_stats` 的分组键，也是 Dashboard 模型筛选的匹配口径：
/// 筛选值来自模型统计列表，两边必须用同一表达式才能选得中。
fn effective_model_sql(alias: &str) -> String {
    format!("COALESCE(NULLIF({alias}.pricing_model, ''), {alias}.model)")
}

/// 把 Dashboard 顶部的 Provider/模型筛选追加到查询条件。
///
/// Provider 按展示名精确匹配（复用 [`provider_name_coalesce`]，会话占位行的
/// 可读名如 "Claude (Session)" 也能选中）；模型按 [`effective_model_sql`] 匹配。
/// 注意：传入 `provider_name` 时调用方必须把 [`providers_join`] 拼进 FROM，
/// 否则 `{provider_alias}.name` 无法解析。
fn push_provider_model_filters(
    conditions: &mut Vec<String>,
    params: &mut Vec<Box<dyn rusqlite::ToSql>>,
    log_alias: &str,
    provider_alias: &str,
    provider_name: Option<&str>,
    model: Option<&str>,
) {
    if let Some(name) = provider_name {
        conditions.push(format!(
            "{} = ?",
            provider_name_coalesce(log_alias, provider_alias)
        ));
        params.push(Box::new(name.to_string()));
    }
    if let Some(m) = model {
        conditions.push(format!("{} = ?", effective_model_sql(log_alias)));
        params.push(Box::new(m.to_string()));
    }
}

pub(crate) fn effective_usage_log_filter(log_alias: &str) -> String {
    usage_log_dedup_filter(log_alias, "")
}

/// [`effective_usage_log_filter`] with an extra condition on the matching proxy
/// row (`proxy_dedup` alias, e.g. `AND proxy_dedup.session_id IN (...)`): a
/// session-log row is dropped only when a proxy row passing that condition
/// duplicates it.
fn usage_log_dedup_filter(log_alias: &str, proxy_condition: &str) -> String {
    let data_source = data_source_expr(log_alias);
    let proxy_data_source = data_source_expr("proxy_dedup");
    format!(
        "NOT (
            {data_source} IN ('session_log', 'codex_session', 'gemini_session', 'opencode_session')
            AND EXISTS (
                SELECT 1
                FROM proxy_request_logs proxy_dedup
                WHERE {proxy_data_source} = 'proxy'
                  {proxy_condition}
                  AND proxy_dedup.app_type = {log_alias}.app_type
                  AND proxy_dedup.status_code >= 200
                  AND proxy_dedup.status_code < 300
                  AND proxy_dedup.input_tokens = {log_alias}.input_tokens
                  AND proxy_dedup.output_tokens = {log_alias}.output_tokens
                  AND proxy_dedup.cache_read_tokens = {log_alias}.cache_read_tokens
                  AND (
                      proxy_dedup.cache_creation_tokens = {log_alias}.cache_creation_tokens
                      OR (
                          {log_alias}.cache_creation_tokens = 0
                          AND {data_source} IN ('codex_session', 'gemini_session', 'opencode_session')
                      )
                  )
                  AND proxy_dedup.created_at BETWEEN
                      {log_alias}.created_at - {SESSION_PROXY_DEDUP_WINDOW_SECONDS}
                      AND {log_alias}.created_at + {SESSION_PROXY_DEDUP_WINDOW_SECONDS}
                  AND (
                      LOWER(proxy_dedup.model) = LOWER({log_alias}.model)
                      OR LOWER(proxy_dedup.model) = 'unknown'
                      OR LOWER({log_alias}.model) = 'unknown'
                  )
            )
        )"
    )
}

/// 跨源去重指纹键。
///
/// `cache_creation_tokens`：Codex/Gemini session 日志不暴露该字段，调用方传 0
/// 表示"未知"，匹配器会放行 proxy 侧任意 cache_creation_tokens 值。
#[derive(Debug, Clone, Copy)]
pub(crate) struct DedupKey<'a> {
    pub app_type: &'a str,
    pub model: &'a str,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_creation_tokens: u32,
    pub created_at: i64,
}

/// session 日志写入前的统一去重判定。
///
/// 命中以下任一条件即跳过插入：① `request_id` 已存在；② 该行所属的本地日已被
/// 汇总（见 [`session_day_already_rolled_up`]，此时额外累加 `rolled_up_skipped`）；
/// ③ 时间窗口内存在与 `key` 匹配的 proxy 日志（指纹去重）。
pub(crate) fn should_skip_session_insert(
    conn: &Connection,
    request_id: &str,
    key: &DedupKey,
    rolled_up_skipped: &mut u32,
) -> Result<bool, AppError> {
    if proxy_request_id_exists(conn, request_id)? {
        return Ok(true);
    }
    if session_day_already_rolled_up(conn, key.app_type, key.created_at)? {
        *rolled_up_skipped += 1;
        return Ok(true);
    }
    has_matching_proxy_usage_log(conn, key)
}

/// 由 `usage_daily_rollups` 主键前缀 (date, app_type) 直接定位。
const ROLLED_UP_DAY_EXISTS_SQL: &str = "SELECT EXISTS(
    SELECT 1 FROM usage_daily_rollups
    WHERE date = date(?2, 'unixepoch', 'localtime') AND app_type = ?1
)";

/// `created_at` 所在的本地日是否已有该 app 的汇总行。
///
/// 一个本地日一旦为某个 app 汇总，当天的明细行就已被删除，之后再导入的同日
/// session 行既无法按 request_id 去重，也无法做指纹去重（指纹去重只匹配同一
/// app_type 仍存在的 proxy 明细）；导入它们会在汇总之上重复计数，所以 session
/// 导入器跳过这些行。代价是一种有意的少计：某天已被汇总后才第一次出现在磁盘上的
/// 会话数据（例如从另一台机器拷来的 Codex 日志，或在 CC Switch 运行期间一直不在
/// 磁盘上、直到那天被汇总后才出现的日志）不会被计入。启动时先同步会话日志再做
/// 首次汇总剪枝，正常情况下不会遇到这种少计。
///
/// 不按当前保留期的剪枝截止时间限定：用户调大保留期后，已汇总的日子可能落在
/// 新的保留窗口内，其中的行同样无法去重。也不限定为导入器自己的占位 provider：
/// 与 proxy 行去重而被丢弃的 session 行，当天只有 proxy provider 的汇总行。
pub(crate) fn session_day_already_rolled_up(
    conn: &Connection,
    app_type: &str,
    created_at: i64,
) -> Result<bool, AppError> {
    conn.query_row(
        ROLLED_UP_DAY_EXISTS_SQL,
        params![app_type, created_at],
        |row| row.get::<_, bool>(0),
    )
    .map_err(|e| AppError::Database(format!("查询用量汇总日期失败: {e}")))
}

fn proxy_request_id_exists(conn: &Connection, request_id: &str) -> Result<bool, AppError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = ?1)",
        params![request_id],
        |row| row.get::<_, bool>(0),
    )
    .map_err(|e| AppError::Database(format!("查询 request_id 失败: {e}")))
}

/// 与 `key` 指纹匹配的 proxy 行（别名 `l`）的 WHERE 条件，参数见 [`proxy_match_params`]。
fn proxy_match_conditions() -> String {
    let l_data_source = data_source_expr("l");
    format!(
        "{l_data_source} = 'proxy'
          AND l.app_type = ?1
          AND l.status_code >= 200
          AND l.status_code < 300
          AND l.input_tokens = ?3
          AND l.output_tokens = ?4
          AND l.cache_read_tokens = ?5
          AND (l.cache_creation_tokens = ?6 OR ?9 = 1)
          AND l.created_at BETWEEN ?7 - ?8 AND ?7 + ?8
          AND (
              LOWER(l.model) = LOWER(?2)
              OR LOWER(l.model) = 'unknown'
              OR LOWER(?2) = 'unknown'
          )"
    )
}

fn proxy_match_params<'a>(
    key: &DedupKey<'a>,
) -> (&'a str, &'a str, i64, i64, i64, i64, i64, i64, i64) {
    let allow_missing_cache_creation =
        matches!(key.app_type, "codex" | "gemini" | "opencode") && key.cache_creation_tokens == 0;
    (
        key.app_type,
        key.model,
        key.input_tokens as i64,
        key.output_tokens as i64,
        key.cache_read_tokens as i64,
        key.cache_creation_tokens as i64,
        key.created_at,
        SESSION_PROXY_DEDUP_WINDOW_SECONDS,
        allow_missing_cache_creation as i64,
    )
}

pub(crate) fn has_matching_proxy_usage_log(
    conn: &Connection,
    key: &DedupKey,
) -> Result<bool, AppError> {
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM proxy_request_logs l WHERE {})",
        proxy_match_conditions()
    );
    conn.query_row(&sql, proxy_match_params(key), |row| row.get::<_, bool>(0))
        .map_err(|e| AppError::Database(format!("查询重复代理用量日志失败: {e}")))
}

/// 与 `key` 指纹匹配的 proxy 行。
#[derive(Debug)]
pub(crate) struct MatchingProxyLog {
    pub request_id: String,
    pub session_id: Option<String>,
}

/// 与 `key` 指纹匹配的全部 proxy 行，按与 `key.created_at` 的时间差由近到远
/// 排列，时间差相同时按 `request_id`，保证每次同步的挑选结果一致。
pub(crate) fn find_matching_proxy_usage_logs(
    conn: &Connection,
    key: &DedupKey,
) -> Result<Vec<MatchingProxyLog>, AppError> {
    let sql = format!(
        "SELECT l.request_id, l.session_id
         FROM proxy_request_logs l
         WHERE {}
         ORDER BY ABS(l.created_at - ?7), l.request_id",
        proxy_match_conditions()
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::Database(format!("查询重复代理用量日志失败: {e}")))?;
    let rows = stmt
        .query_map(proxy_match_params(key), |row| {
            Ok(MatchingProxyLog {
                request_id: row.get(0)?,
                session_id: row.get(1)?,
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| AppError::Database(format!("查询重复代理用量日志失败: {e}")))?;
    Ok(rows)
}

/// 已落库日志行的来源与 token 快照，供 session 同步判断能否用新快照覆盖它。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExistingSessionRow {
    pub data_source: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_creation_tokens: i64,
}

/// 按 `request_id` 读取已存在的日志行；`data_source` 为 NULL 的旧行视作 'proxy'。
pub(crate) fn find_existing_row(
    conn: &Connection,
    request_id: &str,
) -> Result<Option<ExistingSessionRow>, AppError> {
    let data_source = data_source_expr("l");
    let sql = format!(
        "SELECT {data_source}, l.model, l.input_tokens, l.output_tokens,
                l.cache_read_tokens, l.cache_creation_tokens
         FROM proxy_request_logs l
         WHERE l.request_id = ?1"
    );
    conn.query_row(&sql, params![request_id], |row| {
        Ok(ExistingSessionRow {
            data_source: row.get(0)?,
            model: row.get(1)?,
            input_tokens: row.get(2)?,
            output_tokens: row.get(3)?,
            cache_read_tokens: row.get(4)?,
            cache_creation_tokens: row.get(5)?,
        })
    })
    .optional()
    .map_err(|e| AppError::Database(format!("查询已有日志行失败: {e}")))
}

/// 同一 `request_id` 的新 session 快照是否应覆盖已落库的行。
///
/// Claude Code 对同一条 assistant 消息会先写 message_start 的中间 usage、
/// 再写最终 usage；后台同步若恰好在两者之间运行，落库的是中间快照。Gemini
/// 会话文件则会被整体重写并带上更新后的 token。规则：
/// - 只覆盖本来源（`data_source`）写入的行，proxy 行永不修改；
/// - 至少一个 token 维度或模型发生变化；
/// - 新快照的 output 不小于已存值，较早/残缺的快照不能把最终用量降级。
pub(crate) fn session_snapshot_supersedes(
    existing: &ExistingSessionRow,
    new: &DedupKey,
    data_source: &str,
) -> bool {
    let changed = existing.model != new.model
        || existing.input_tokens != i64::from(new.input_tokens)
        || existing.output_tokens != i64::from(new.output_tokens)
        || existing.cache_read_tokens != i64::from(new.cache_read_tokens)
        || existing.cache_creation_tokens != i64::from(new.cache_creation_tokens);
    existing.data_source == data_source
        && changed
        && i64::from(new.output_tokens) >= existing.output_tokens
}

/// session 行的费用列（十进制字符串，无定价时全部为 "0"）。
pub(crate) struct SessionCosts {
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_creation: String,
    pub total: String,
}

impl SessionCosts {
    pub(crate) fn from_breakdown(cost: Option<CostBreakdown>) -> Self {
        match cost {
            Some(cost) => Self {
                input: cost.input_cost.to_string(),
                output: cost.output_cost.to_string(),
                cache_read: cost.cache_read_cost.to_string(),
                cache_creation: cost.cache_creation_cost.to_string(),
                total: cost.total_cost.to_string(),
            },
            None => Self {
                input: "0".to_string(),
                output: "0".to_string(),
                cache_read: "0".to_string(),
                cache_creation: "0".to_string(),
                total: "0".to_string(),
            },
        }
    }
}

/// 用新的 token 快照及重算后的费用覆盖一条 session 行，返回是否有行被修改。
///
/// WHERE 同时约束 `data_source`，因此 proxy（含 NULL）来源的行永远不会被改写。
pub(crate) fn update_session_snapshot(
    conn: &Connection,
    request_id: &str,
    data_source: &str,
    key: &DedupKey,
    costs: &SessionCosts,
) -> Result<bool, AppError> {
    let data_source_sql = data_source_expr("proxy_request_logs");
    let sql = format!(
        "UPDATE proxy_request_logs SET
            model = ?1, request_model = ?1,
            input_tokens = ?2, output_tokens = ?3,
            cache_read_tokens = ?4, cache_creation_tokens = ?5,
            input_cost_usd = ?6, output_cost_usd = ?7, cache_read_cost_usd = ?8,
            cache_creation_cost_usd = ?9, total_cost_usd = ?10
         WHERE request_id = ?11 AND {data_source_sql} = ?12"
    );
    let changed = conn
        .execute(
            &sql,
            params![
                key.model,
                key.input_tokens,
                key.output_tokens,
                key.cache_read_tokens,
                key.cache_creation_tokens,
                costs.input,
                costs.output,
                costs.cache_read,
                costs.cache_creation,
                costs.total,
                request_id,
                data_source,
            ],
        )
        .map_err(|e| AppError::Database(format!("更新会话日志快照失败: {e}")))?;
    Ok(changed > 0)
}

#[derive(Debug, Clone, Default)]
struct RollupDateBounds {
    start: Option<String>,
    end: Option<String>,
    is_empty: bool,
}

fn local_datetime_from_timestamp(ts: i64) -> Result<chrono::DateTime<Local>, AppError> {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .ok_or_else(|| AppError::Database(format!("无法解析本地时间戳: {ts}")))
}

fn compute_rollup_date_bounds(
    start_ts: Option<i64>,
    end_ts: Option<i64>,
) -> Result<RollupDateBounds, AppError> {
    let start = match start_ts {
        Some(ts) => {
            let local = local_datetime_from_timestamp(ts)?;
            let day = local.date_naive();
            if local.time().num_seconds_from_midnight() == 0 {
                Some(day.format("%Y-%m-%d").to_string())
            } else {
                day.succ_opt()
                    .map(|next| next.format("%Y-%m-%d").to_string())
            }
        }
        None => None,
    };

    let end = match end_ts {
        Some(ts) => {
            let local = local_datetime_from_timestamp(ts)?;
            let day = local.date_naive();
            if local.time().hour() == 23 && local.time().minute() == 59 {
                Some(day.format("%Y-%m-%d").to_string())
            } else {
                day.pred_opt()
                    .map(|prev| prev.format("%Y-%m-%d").to_string())
            }
        }
        None => None,
    };

    let is_empty = matches!((&start, &end), (Some(start), Some(end)) if start > end);

    Ok(RollupDateBounds {
        start,
        end,
        is_empty,
    })
}

fn push_rollup_date_filters(
    conditions: &mut Vec<String>,
    params: &mut Vec<Box<dyn rusqlite::ToSql>>,
    column: &str,
    bounds: &RollupDateBounds,
) {
    if bounds.is_empty {
        conditions.push("1 = 0".to_string());
        return;
    }

    if let Some(start) = &bounds.start {
        conditions.push(format!("{column} >= ?"));
        params.push(Box::new(start.clone()));
    }

    if let Some(end) = &bounds.end {
        conditions.push(format!("{column} <= ?"));
        params.push(Box::new(end.clone()));
    }
}

fn local_day_start_rfc3339(day: NaiveDate) -> String {
    let local_midnight = day
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| match Local.from_local_datetime(&naive) {
            chrono::LocalResult::Single(dt) => Some(dt),
            chrono::LocalResult::Ambiguous(earliest, _) => Some(earliest),
            chrono::LocalResult::None => None,
        })
        .unwrap_or_else(Local::now);

    local_midnight.to_rfc3339()
}

/// 趋势图的 rollup 侧：按日期聚合 `[start_ts, end_ts]` 完整覆盖的本地日的
/// `usage_daily_rollups`。日期边界复用 [`compute_rollup_date_bounds`]，app / provider /
/// model 筛选与汇总的 rollup 侧一致，因此趋势合计与 `get_usage_summary` 对得上。
fn rollup_trend_buckets(
    conn: &Connection,
    start_ts: i64,
    end_ts: i64,
    app_type: Option<&str>,
    provider_name: Option<&str>,
    model: Option<&str>,
) -> Result<Vec<(NaiveDate, TrendBucket)>, AppError> {
    let rollup_bounds = compute_rollup_date_bounds(Some(start_ts), Some(end_ts))?;
    let mut rollup_conditions = Vec::new();
    let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    push_rollup_date_filters(
        &mut rollup_conditions,
        &mut rollup_params,
        "r.date",
        &rollup_bounds,
    );
    if let Some(at) = app_type {
        rollup_conditions.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
        rollup_params.push(Box::new(at.to_string()));
    }
    push_provider_model_filters(
        &mut rollup_conditions,
        &mut rollup_params,
        "r",
        "p2",
        provider_name,
        model,
    );

    let rollup_where = if rollup_conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", rollup_conditions.join(" AND "))
    };
    let rollup_join = if provider_name.is_some() {
        providers_join("r", "p2")
    } else {
        String::new()
    };

    let fresh_input_rollup = fresh_input_sql("r");
    let rollup_sql = format!(
        "SELECT
            r.date,
            COALESCE(SUM(r.request_count), 0),
            COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0),
            COALESCE(SUM({fresh_input_rollup} + r.output_tokens), 0),
            COALESCE(SUM({fresh_input_rollup}), 0),
            COALESCE(SUM(r.output_tokens), 0),
            COALESCE(SUM(r.cache_creation_tokens), 0),
            COALESCE(SUM(r.cache_read_tokens), 0)
        FROM usage_daily_rollups r {rollup_join}
        {rollup_where}
        GROUP BY r.date
        ORDER BY r.date ASC"
    );

    let mut rollup_stmt = conn.prepare(&rollup_sql)?;
    let rollup_row_mapper =
        |row: &rusqlite::Row| Ok((row.get::<_, String>(0)?, TrendBucket::from_row(row)?));
    let rollup_param_refs: Vec<&dyn rusqlite::ToSql> =
        rollup_params.iter().map(|param| param.as_ref()).collect();
    let rollup_rows = rollup_stmt.query_map(rollup_param_refs.as_slice(), rollup_row_mapper)?;

    let mut buckets = Vec::new();
    for row in rollup_rows {
        let (bucket_date, bucket) = row?;
        let date = NaiveDate::parse_from_str(&bucket_date, "%Y-%m-%d")
            .map_err(|err| AppError::Database(format!("解析 rollup 趋势日期失败: {err}")))?;
        buckets.push((date, bucket));
    }
    Ok(buckets)
}

impl Database {
    /// 获取使用量汇总
    pub fn get_usage_summary(
        &self,
        start_date: Option<i64>,
        end_date: Option<i64>,
        app_type: Option<&str>,
        provider_name: Option<&str>,
        model: Option<&str>,
    ) -> Result<UsageSummary, AppError> {
        let conn = lock_conn!(self.conn);

        // Build detail WHERE clause
        let mut conditions = vec![effective_usage_log_filter("l")];
        let mut params_vec: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(start) = start_date {
            conditions.push("l.created_at >= ?".to_string());
            params_vec.push(Box::new(start));
        }
        if let Some(end) = end_date {
            conditions.push("l.created_at <= ?".to_string());
            params_vec.push(Box::new(end));
        }
        if let Some(at) = app_type {
            conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
            params_vec.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut conditions,
            &mut params_vec,
            "l",
            "p",
            provider_name,
            model,
        );

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };
        let detail_join = if provider_name.is_some() {
            providers_join("l", "p")
        } else {
            String::new()
        };

        // Only include rolled-up rows for full local days that are fully covered by the range.
        let mut rollup_conditions: Vec<String> = Vec::new();
        let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let rollup_bounds = compute_rollup_date_bounds(start_date, end_date)?;

        push_rollup_date_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r.date",
            &rollup_bounds,
        );
        if let Some(at) = app_type {
            rollup_conditions.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
            rollup_params.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r",
            "p2",
            provider_name,
            model,
        );

        let rollup_where = if rollup_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", rollup_conditions.join(" AND "))
        };
        let rollup_join = if provider_name.is_some() {
            providers_join("r", "p2")
        } else {
            String::new()
        };

        let fresh_input_detail = fresh_input_sql("l");
        let fresh_input_rollup = fresh_input_sql("r");
        let sql = format!(
            "SELECT
                COALESCE(d.total_requests, 0) + COALESCE(r.total_requests, 0),
                COALESCE(d.total_cost, 0) + COALESCE(r.total_cost, 0),
                COALESCE(d.total_input_tokens, 0) + COALESCE(r.total_input_tokens, 0),
                COALESCE(d.total_output_tokens, 0) + COALESCE(r.total_output_tokens, 0),
                COALESCE(d.total_cache_creation_tokens, 0) + COALESCE(r.total_cache_creation_tokens, 0),
                COALESCE(d.total_cache_read_tokens, 0) + COALESCE(r.total_cache_read_tokens, 0),
                COALESCE(d.success_count, 0) + COALESCE(r.success_count, 0)
            FROM
                (SELECT
                    COUNT(*) as total_requests,
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as total_cost,
                    COALESCE(SUM({fresh_input_detail}), 0) as total_input_tokens,
                    COALESCE(SUM(l.output_tokens), 0) as total_output_tokens,
                    COALESCE(SUM(l.cache_creation_tokens), 0) as total_cache_creation_tokens,
                    COALESCE(SUM(l.cache_read_tokens), 0) as total_cache_read_tokens,
                    COALESCE(SUM(CASE WHEN l.status_code >= 200 AND l.status_code < 300 THEN 1 ELSE 0 END), 0) as success_count
                 FROM proxy_request_logs l {detail_join} {where_clause}) d,
                (SELECT
                    COALESCE(SUM(r.request_count), 0) as total_requests,
                    COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0) as total_cost,
                    COALESCE(SUM({fresh_input_rollup}), 0) as total_input_tokens,
                    COALESCE(SUM(r.output_tokens), 0) as total_output_tokens,
                    COALESCE(SUM(r.cache_creation_tokens), 0) as total_cache_creation_tokens,
                    COALESCE(SUM(r.cache_read_tokens), 0) as total_cache_read_tokens,
                    COALESCE(SUM(r.success_count), 0) as success_count
                 FROM usage_daily_rollups r {rollup_join} {rollup_where}) r"
        );

        // Combine params: detail params first, then rollup params
        let mut all_params: Vec<Box<dyn rusqlite::ToSql>> = params_vec;
        all_params.extend(rollup_params);
        let param_refs: Vec<&dyn rusqlite::ToSql> = all_params.iter().map(|p| p.as_ref()).collect();

        let result = conn.query_row(&sql, param_refs.as_slice(), |row| {
            let total_requests: i64 = row.get(0)?;
            let total_cost: f64 = row.get(1)?;
            let total_input_tokens: i64 = row.get(2)?;
            let total_output_tokens: i64 = row.get(3)?;
            let total_cache_creation_tokens: i64 = row.get(4)?;
            let total_cache_read_tokens: i64 = row.get(5)?;
            let success_count: i64 = row.get(6)?;

            let success_rate = if total_requests > 0 {
                (success_count as f32 / total_requests as f32) * 100.0
            } else {
                0.0
            };

            let (real_total_tokens, cache_hit_rate) = derive_real_total_and_hit_rate(
                total_input_tokens as u64,
                total_output_tokens as u64,
                total_cache_creation_tokens as u64,
                total_cache_read_tokens as u64,
            );

            Ok(UsageSummary {
                total_requests: total_requests as u64,
                total_cost: format!("{total_cost:.6}"),
                total_input_tokens: total_input_tokens as u64,
                total_output_tokens: total_output_tokens as u64,
                total_cache_creation_tokens: total_cache_creation_tokens as u64,
                total_cache_read_tokens: total_cache_read_tokens as u64,
                success_rate,
                real_total_tokens,
                cache_hit_rate,
            })
        })?;

        Ok(result)
    }

    /// 按 app_type 维度拆分的使用量汇总，用于 Dashboard 的分应用展示条。
    /// 返回所有有数据的 app_type，按 real_total_tokens 降序。
    ///
    /// Single SQL with `GROUP BY app_type` — avoids the N+1 round-trip that
    /// would result from invoking `get_usage_summary` once per app_type.
    pub fn get_usage_summary_by_app(
        &self,
        start_date: Option<i64>,
        end_date: Option<i64>,
        provider_name: Option<&str>,
        model: Option<&str>,
    ) -> Result<Vec<UsageSummaryByApp>, AppError> {
        let conn = lock_conn!(self.conn);

        let mut detail_conditions = vec![effective_usage_log_filter("l")];
        let mut detail_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(start) = start_date {
            detail_conditions.push("l.created_at >= ?".to_string());
            detail_params.push(Box::new(start));
        }
        if let Some(end) = end_date {
            detail_conditions.push("l.created_at <= ?".to_string());
            detail_params.push(Box::new(end));
        }
        push_provider_model_filters(
            &mut detail_conditions,
            &mut detail_params,
            "l",
            "p",
            provider_name,
            model,
        );
        let detail_where = format!("WHERE {}", detail_conditions.join(" AND "));
        let detail_join = if provider_name.is_some() {
            providers_join("l", "p")
        } else {
            String::new()
        };

        let rollup_bounds = compute_rollup_date_bounds(start_date, end_date)?;
        let mut rollup_conditions: Vec<String> = Vec::new();
        let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        push_rollup_date_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r.date",
            &rollup_bounds,
        );
        push_provider_model_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r",
            "p2",
            provider_name,
            model,
        );
        let rollup_where = if rollup_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", rollup_conditions.join(" AND "))
        };
        let rollup_join = if provider_name.is_some() {
            providers_join("r", "p2")
        } else {
            String::new()
        };

        let fresh_input_detail = fresh_input_sql("l");
        let fresh_input_rollup = fresh_input_sql("r");
        // 折叠 claude-desktop → claude：内层投影成同一桶名，外层 GROUP BY 自然合并。
        let detail_app_type = folded_app_type_sql("l.app_type");
        let rollup_app_type = folded_app_type_sql("r.app_type");

        let sql = format!(
            "SELECT app_type,
                SUM(req_count) as req_count,
                SUM(cost) as cost,
                SUM(input_t) as input_t,
                SUM(output_t) as output_t,
                SUM(cache_create_t) as cache_create_t,
                SUM(cache_read_t) as cache_read_t,
                SUM(success_count) as success_count
            FROM (
                SELECT {detail_app_type} as app_type,
                    COUNT(*) as req_count,
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as cost,
                    COALESCE(SUM({fresh_input_detail}), 0) as input_t,
                    COALESCE(SUM(l.output_tokens), 0) as output_t,
                    COALESCE(SUM(l.cache_creation_tokens), 0) as cache_create_t,
                    COALESCE(SUM(l.cache_read_tokens), 0) as cache_read_t,
                    COALESCE(SUM(CASE WHEN l.status_code >= 200 AND l.status_code < 300 THEN 1 ELSE 0 END), 0) as success_count
                FROM proxy_request_logs l {detail_join} {detail_where}
                GROUP BY l.app_type
                UNION ALL
                SELECT {rollup_app_type} as app_type,
                    COALESCE(SUM(r.request_count), 0),
                    COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0),
                    COALESCE(SUM({fresh_input_rollup}), 0),
                    COALESCE(SUM(r.output_tokens), 0),
                    COALESCE(SUM(r.cache_creation_tokens), 0),
                    COALESCE(SUM(r.cache_read_tokens), 0),
                    COALESCE(SUM(r.success_count), 0)
                FROM usage_daily_rollups r {rollup_join} {rollup_where}
                GROUP BY r.app_type
            )
            GROUP BY app_type"
        );

        let mut combined: Vec<Box<dyn rusqlite::ToSql>> = detail_params;
        combined.extend(rollup_params);
        let refs: Vec<&dyn rusqlite::ToSql> = combined.iter().map(|p| p.as_ref()).collect();

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), |row| {
            let app_type: String = row.get(0)?;
            let total_requests: i64 = row.get(1)?;
            let total_cost: f64 = row.get(2)?;
            let total_input_tokens: i64 = row.get(3)?;
            let total_output_tokens: i64 = row.get(4)?;
            let total_cache_creation_tokens: i64 = row.get(5)?;
            let total_cache_read_tokens: i64 = row.get(6)?;
            let success_count: i64 = row.get(7)?;

            let success_rate = if total_requests > 0 {
                (success_count as f32 / total_requests as f32) * 100.0
            } else {
                0.0
            };
            let (real_total_tokens, cache_hit_rate) = derive_real_total_and_hit_rate(
                total_input_tokens as u64,
                total_output_tokens as u64,
                total_cache_creation_tokens as u64,
                total_cache_read_tokens as u64,
            );

            Ok(UsageSummaryByApp {
                app_type,
                summary: UsageSummary {
                    total_requests: total_requests as u64,
                    total_cost: format!("{total_cost:.6}"),
                    total_input_tokens: total_input_tokens as u64,
                    total_output_tokens: total_output_tokens as u64,
                    total_cache_creation_tokens: total_cache_creation_tokens as u64,
                    total_cache_read_tokens: total_cache_read_tokens as u64,
                    success_rate,
                    real_total_tokens,
                    cache_hit_rate,
                },
            })
        })?;

        let mut summaries = Vec::new();
        for row in rows {
            let item = row?;
            if item.summary.total_requests == 0 && item.summary.real_total_tokens == 0 {
                continue;
            }
            summaries.push(item);
        }
        summaries.sort_by(|a, b| {
            b.summary
                .real_total_tokens
                .cmp(&a.summary.real_total_tokens)
        });
        Ok(summaries)
    }

    /// 获取每日趋势（滑动窗口，<=24h 按小时，>24h 按天，窗口与汇总一致）
    pub fn get_daily_trends(
        &self,
        start_date: Option<i64>,
        end_date: Option<i64>,
        app_type: Option<&str>,
        provider_name: Option<&str>,
        model: Option<&str>,
    ) -> Result<Vec<DailyStats>, AppError> {
        let conn = lock_conn!(self.conn);

        let end_ts = end_date.unwrap_or_else(|| Local::now().timestamp());
        let mut start_ts = start_date.unwrap_or_else(|| end_ts - 24 * 60 * 60);

        if start_ts >= end_ts {
            start_ts = end_ts - 24 * 60 * 60;
        }

        let duration = end_ts - start_ts;
        if duration <= 24 * 60 * 60 {
            let bucket_seconds: i64 = 60 * 60;
            let mut bucket_count: i64 = if duration <= 0 {
                1
            } else {
                (duration + bucket_seconds - 1) / bucket_seconds
            };

            if bucket_count < 1 {
                bucket_count = 1;
            }

            let mut extra_conditions: Vec<String> = Vec::new();
            let mut extra_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
            if let Some(at) = app_type {
                extra_conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
                extra_params.push(Box::new(at.to_string()));
            }
            push_provider_model_filters(
                &mut extra_conditions,
                &mut extra_params,
                "l",
                "p",
                provider_name,
                model,
            );
            let extra_filter = extra_conditions
                .iter()
                .map(|c| format!("AND {c}"))
                .collect::<Vec<_>>()
                .join(" ");
            let detail_join = if provider_name.is_some() {
                providers_join("l", "p")
            } else {
                String::new()
            };

            let effective_filter = effective_usage_log_filter("l");
            let fresh_input = fresh_input_sql("l");
            let sql = format!(
                "SELECT
                    CAST((l.created_at - ?1) / ?3 AS INTEGER) as bucket_idx,
                    COUNT(*) as request_count,
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as total_cost,
                    COALESCE(SUM({fresh_input} + l.output_tokens), 0) as total_tokens,
                    COALESCE(SUM({fresh_input}), 0) as total_input_tokens,
                    COALESCE(SUM(l.output_tokens), 0) as total_output_tokens,
                    COALESCE(SUM(l.cache_creation_tokens), 0) as total_cache_creation_tokens,
                    COALESCE(SUM(l.cache_read_tokens), 0) as total_cache_read_tokens
                FROM proxy_request_logs l {detail_join}
                WHERE l.created_at >= ?1 AND l.created_at <= ?2
                  AND {effective_filter} {extra_filter}
                GROUP BY bucket_idx
                ORDER BY bucket_idx ASC"
            );

            let mut stmt = conn.prepare(&sql)?;
            let row_mapper =
                |row: &rusqlite::Row| Ok((row.get::<_, i64>(0)?, TrendBucket::from_row(row)?));

            let mut map: HashMap<i64, TrendBucket> = HashMap::new();

            let mut all_params: Vec<Box<dyn rusqlite::ToSql>> = vec![
                Box::new(start_ts),
                Box::new(end_ts),
                Box::new(bucket_seconds),
            ];
            all_params.extend(extra_params);
            let param_refs: Vec<&dyn rusqlite::ToSql> =
                all_params.iter().map(|p| p.as_ref()).collect();
            let rows = stmt.query_map(param_refs.as_slice(), row_mapper)?;
            for row in rows {
                let (bucket_idx, bucket) = row?;
                if bucket_idx < 0 {
                    continue;
                }
                // 时长恰为整小时时，created_at == end_ts 的行会算出 bucket_count，
                // 钳位到末桶后必须与已有聚合相加，不能覆盖。
                let idx = bucket_idx.min(bucket_count - 1);
                map.entry(idx).or_default().add(&bucket);
            }

            // 窗口完整覆盖的本地日，其明细可能已汇总进 usage_daily_rollups 并被清理，
            // 汇总会计入这些 rollup，趋势也必须计入，否则两者对不上。rollup 没有小时
            // 粒度，整日合计记到包含该日本地零点的小时桶（钳位到桶范围内）。
            for (date, bucket) in
                rollup_trend_buckets(&conn, start_ts, end_ts, app_type, provider_name, model)?
            {
                let day_start = local_midnight_ts(date)?;
                let idx = (day_start - start_ts)
                    .div_euclid(bucket_seconds)
                    .clamp(0, bucket_count - 1);
                map.entry(idx).or_default().add(&bucket);
            }

            let mut stats = Vec::with_capacity(bucket_count as usize);
            for i in 0..bucket_count {
                let bucket_start_ts = start_ts + i * bucket_seconds;
                let bucket_start = local_datetime_from_timestamp(bucket_start_ts)?;
                let date = bucket_start.to_rfc3339();
                let bucket = map.remove(&i).unwrap_or_default();
                stats.push(bucket.into_daily_stats(date));
            }

            return Ok(stats);
        }

        let start_day = local_datetime_from_timestamp(start_ts)?.date_naive();
        let end_day = local_datetime_from_timestamp(end_ts)?.date_naive();
        let bucket_count = (end_day.signed_duration_since(start_day).num_days() + 1) as usize;

        let mut extra_conditions: Vec<String> = Vec::new();
        let mut extra_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(at) = app_type {
            extra_conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
            extra_params.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut extra_conditions,
            &mut extra_params,
            "l",
            "p",
            provider_name,
            model,
        );
        let extra_filter = extra_conditions
            .iter()
            .map(|c| format!("AND {c}"))
            .collect::<Vec<_>>()
            .join(" ");
        let detail_join = if provider_name.is_some() {
            providers_join("l", "p")
        } else {
            String::new()
        };

        let effective_filter = effective_usage_log_filter("l");
        let fresh_input = fresh_input_sql("l");
        let detail_sql = format!(
            "SELECT
                date(l.created_at, 'unixepoch', 'localtime') as bucket_date,
                COUNT(*) as request_count,
                COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as total_cost,
                COALESCE(SUM({fresh_input} + l.output_tokens), 0) as total_tokens,
                COALESCE(SUM({fresh_input}), 0) as total_input_tokens,
                COALESCE(SUM(l.output_tokens), 0) as total_output_tokens,
                COALESCE(SUM(l.cache_creation_tokens), 0) as total_cache_creation_tokens,
                COALESCE(SUM(l.cache_read_tokens), 0) as total_cache_read_tokens
            FROM proxy_request_logs l {detail_join}
            WHERE l.created_at >= ?1 AND l.created_at <= ?2
              AND {effective_filter} {extra_filter}
            GROUP BY bucket_date
            ORDER BY bucket_date ASC"
        );

        let mut detail_stmt = conn.prepare(&detail_sql)?;
        let detail_row_mapper =
            |row: &rusqlite::Row| Ok((row.get::<_, String>(0)?, TrendBucket::from_row(row)?));

        let mut map: HashMap<NaiveDate, TrendBucket> = HashMap::new();
        let mut detail_all_params: Vec<Box<dyn rusqlite::ToSql>> =
            vec![Box::new(start_ts), Box::new(end_ts)];
        detail_all_params.extend(extra_params);
        let detail_param_refs: Vec<&dyn rusqlite::ToSql> =
            detail_all_params.iter().map(|p| p.as_ref()).collect();
        let detail_rows = detail_stmt.query_map(detail_param_refs.as_slice(), detail_row_mapper)?;

        for row in detail_rows {
            let (bucket_date, bucket) = row?;
            let date = NaiveDate::parse_from_str(&bucket_date, "%Y-%m-%d")
                .map_err(|err| AppError::Database(format!("解析趋势日期失败: {err}")))?;
            map.entry(date).or_default().add(&bucket);
        }

        for (date, bucket) in
            rollup_trend_buckets(&conn, start_ts, end_ts, app_type, provider_name, model)?
        {
            map.entry(date).or_default().add(&bucket);
        }

        let mut stats = Vec::with_capacity(bucket_count);
        let mut current_day = start_day;
        for _ in 0..bucket_count {
            let date = local_day_start_rfc3339(current_day);
            let bucket = map.remove(&current_day).unwrap_or_default();
            stats.push(bucket.into_daily_stats(date));

            current_day = current_day.succ_opt().unwrap_or(current_day);
        }

        Ok(stats)
    }

    /// 获取 Provider 统计
    pub fn get_provider_stats(
        &self,
        start_date: Option<i64>,
        end_date: Option<i64>,
        app_type: Option<&str>,
        provider_name: Option<&str>,
        model: Option<&str>,
    ) -> Result<Vec<ProviderStats>, AppError> {
        let conn = lock_conn!(self.conn);

        let mut detail_conditions = vec![effective_usage_log_filter("l")];
        let mut detail_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(start) = start_date {
            detail_conditions.push("l.created_at >= ?".to_string());
            detail_params.push(Box::new(start));
        }
        if let Some(end) = end_date {
            detail_conditions.push("l.created_at <= ?".to_string());
            detail_params.push(Box::new(end));
        }
        if let Some(at) = app_type {
            detail_conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
            detail_params.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut detail_conditions,
            &mut detail_params,
            "l",
            "p",
            provider_name,
            model,
        );
        let detail_where = if detail_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", detail_conditions.join(" AND "))
        };

        let mut rollup_conditions = Vec::new();
        let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let rollup_bounds = compute_rollup_date_bounds(start_date, end_date)?;
        push_rollup_date_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r.date",
            &rollup_bounds,
        );
        if let Some(at) = app_type {
            rollup_conditions.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
            rollup_params.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r",
            "p2",
            provider_name,
            model,
        );
        let rollup_where = if rollup_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", rollup_conditions.join(" AND "))
        };

        // UNION detail logs + rollup data, then aggregate
        let detail_pname = provider_name_coalesce("l", "p");
        let rollup_pname = provider_name_coalesce("r", "p2");
        let fresh_input_detail = fresh_input_sql("l");
        let fresh_input_rollup = fresh_input_sql("r");
        let sql = format!(
            "SELECT
                provider_id, app_type, provider_name,
                SUM(request_count) as request_count,
                SUM(total_tokens) as total_tokens,
                SUM(total_cost) as total_cost,
                SUM(success_count) as success_count,
                CASE WHEN SUM(request_count) > 0
                    THEN SUM(latency_sum) / SUM(request_count)
                    ELSE 0 END as avg_latency
            FROM (
                SELECT l.provider_id, l.app_type,
                    {detail_pname} as provider_name,
                    COUNT(*) as request_count,
                    COALESCE(SUM({fresh_input_detail} + l.output_tokens), 0) as total_tokens,
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as total_cost,
                    COALESCE(SUM(CASE WHEN l.status_code >= 200 AND l.status_code < 300 THEN 1 ELSE 0 END), 0) as success_count,
                    COALESCE(SUM(l.latency_ms), 0) as latency_sum
                FROM proxy_request_logs l
                LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type
                {detail_where}
                GROUP BY l.provider_id, l.app_type
                UNION ALL
                SELECT r.provider_id, r.app_type,
                    {rollup_pname} as provider_name,
                    COALESCE(SUM(r.request_count), 0),
                    COALESCE(SUM({fresh_input_rollup} + r.output_tokens), 0),
                    COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0),
                    COALESCE(SUM(r.success_count), 0),
                    COALESCE(SUM(r.avg_latency_ms * r.request_count), 0)
                FROM usage_daily_rollups r
                LEFT JOIN providers p2 ON r.provider_id = p2.id AND r.app_type = p2.app_type
                {rollup_where}
                GROUP BY r.provider_id, r.app_type
            )
            GROUP BY provider_id, app_type
            ORDER BY total_cost DESC"
        );

        let mut stmt = conn.prepare(&sql)?;
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = detail_params;
        params.extend(rollup_params);
        let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let row_mapper = |row: &rusqlite::Row| {
            let request_count: i64 = row.get(3)?;
            let success_count: i64 = row.get(6)?;
            let success_rate = if request_count > 0 {
                (success_count as f32 / request_count as f32) * 100.0
            } else {
                0.0
            };

            Ok(ProviderStats {
                provider_id: row.get(0)?,
                provider_name: row.get(2)?,
                request_count: request_count as u64,
                total_tokens: row.get::<_, i64>(4)? as u64,
                total_cost: format!("{:.6}", row.get::<_, f64>(5)?),
                success_rate,
                avg_latency_ms: row.get::<_, f64>(7)? as u64,
            })
        };

        let rows = stmt.query_map(param_refs.as_slice(), row_mapper)?;

        let mut stats = Vec::new();
        for row in rows {
            stats.push(row?);
        }

        Ok(stats)
    }

    /// 获取模型统计
    pub fn get_model_stats(
        &self,
        start_date: Option<i64>,
        end_date: Option<i64>,
        app_type: Option<&str>,
        provider_name: Option<&str>,
        model: Option<&str>,
    ) -> Result<Vec<ModelStats>, AppError> {
        let conn = lock_conn!(self.conn);

        let mut detail_conditions = vec![effective_usage_log_filter("l")];
        let mut detail_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(start) = start_date {
            detail_conditions.push("l.created_at >= ?".to_string());
            detail_params.push(Box::new(start));
        }
        if let Some(end) = end_date {
            detail_conditions.push("l.created_at <= ?".to_string());
            detail_params.push(Box::new(end));
        }
        if let Some(at) = app_type {
            detail_conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
            detail_params.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut detail_conditions,
            &mut detail_params,
            "l",
            "p",
            provider_name,
            model,
        );
        let detail_where = if detail_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", detail_conditions.join(" AND "))
        };
        let detail_join = if provider_name.is_some() {
            providers_join("l", "p")
        } else {
            String::new()
        };

        let mut rollup_conditions = Vec::new();
        let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let rollup_bounds = compute_rollup_date_bounds(start_date, end_date)?;
        push_rollup_date_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r.date",
            &rollup_bounds,
        );
        if let Some(at) = app_type {
            rollup_conditions.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
            rollup_params.push(Box::new(at.to_string()));
        }
        push_provider_model_filters(
            &mut rollup_conditions,
            &mut rollup_params,
            "r",
            "p2",
            provider_name,
            model,
        );
        let rollup_where = if rollup_conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", rollup_conditions.join(" AND "))
        };
        let rollup_join = if provider_name.is_some() {
            providers_join("r", "p2")
        } else {
            String::new()
        };

        // UNION detail logs + rollup data
        //
        // 分组键用「有效计价模型」：pricing_model 非空时优先（成本就是按它的
        // 定价算的，金额与定价表自洽），NULL/'' 回落 model。默认 response 计价
        // 模式下两者相同，行为不变；request 模式 + 路由接管下，钱挂在实际计价
        // 基准名下，而不是上游回显/客户端别名名下。
        let fresh_input_detail = fresh_input_sql("l");
        let fresh_input_rollup = fresh_input_sql("r");
        let detail_model = effective_model_sql("l");
        let rollup_model = effective_model_sql("r");
        let sql = format!(
            "SELECT
                model,
                SUM(request_count) as request_count,
                SUM(total_tokens) as total_tokens,
                SUM(total_cost) as total_cost
            FROM (
                SELECT {detail_model} as model,
                    COUNT(*) as request_count,
                    COALESCE(SUM({fresh_input_detail} + l.output_tokens), 0) as total_tokens,
                    COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as total_cost
                FROM proxy_request_logs l
                {detail_join}
                {detail_where}
                GROUP BY {detail_model}
                UNION ALL
                SELECT {rollup_model},
                    COALESCE(SUM(r.request_count), 0),
                    COALESCE(SUM({fresh_input_rollup} + r.output_tokens), 0),
                    COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0)
                FROM usage_daily_rollups r
                {rollup_join}
                {rollup_where}
                GROUP BY {rollup_model}
            )
            GROUP BY model
            ORDER BY total_cost DESC"
        );

        let mut stmt = conn.prepare(&sql)?;
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = detail_params;
        params.extend(rollup_params);
        let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let row_mapper = |row: &rusqlite::Row| {
            let request_count: i64 = row.get(1)?;
            let total_cost: f64 = row.get(3)?;
            let avg_cost = if request_count > 0 {
                total_cost / request_count as f64
            } else {
                0.0
            };

            Ok(ModelStats {
                model: row.get(0)?,
                request_count: request_count as u64,
                total_tokens: row.get::<_, i64>(2)? as u64,
                total_cost: format!("{total_cost:.6}"),
                avg_cost_per_request: format!("{avg_cost:.6}"),
            })
        };

        let rows = stmt.query_map(param_refs.as_slice(), row_mapper)?;

        let mut stats = Vec::new();
        for row in rows {
            stats.push(row?);
        }

        Ok(stats)
    }

    /// 获取请求日志列表（分页）
    pub fn get_request_logs(
        &self,
        filters: &LogFilters,
        page: u32,
        page_size: u32,
    ) -> Result<PaginatedLogs, AppError> {
        let conn = lock_conn!(self.conn);

        let mut conditions = vec![effective_usage_log_filter("l")];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(ref app_type) = filters.app_type {
            // 仅过滤口径折叠 claude-desktop→claude；行投影仍返回原始 app_type，
            // 详情面板据此展示真实入口（路由接管账单审计需要）。
            conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
            params.push(Box::new(app_type.clone()));
        }
        // 与 Dashboard 顶部下拉筛选同口径：Provider 按展示名精确匹配（会话占位
        // 行如 "Claude (Session)" 也能命中），模型按有效计价模型匹配。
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
        if let Some(class) = filters.status_class.as_deref() {
            conditions.push(status_class_condition(class)?.to_string());
        }
        if let Some(pattern) = log_search_pattern(filters.search.as_deref())? {
            // 占位符是匿名 `?`，按出现顺序绑定：同一模式要推入四次。
            conditions.push(
                "(l.request_id LIKE ? ESCAPE '\\' OR l.model LIKE ? ESCAPE '\\' \
                 OR l.request_model LIKE ? ESCAPE '\\' OR l.error_message LIKE ? ESCAPE '\\')"
                    .to_string(),
            );
            for _ in 0..4 {
                params.push(Box::new(pattern.clone()));
            }
        }
        if let Some(start) = filters.start_date {
            conditions.push("l.created_at >= ?".to_string());
            params.push(Box::new(start));
        }
        if let Some(end) = filters.end_date {
            conditions.push("l.created_at <= ?".to_string());
            params.push(Box::new(end));
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        // 获取总数
        let count_sql = format!(
            "SELECT COUNT(*) FROM proxy_request_logs l
             LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type
             {where_clause}"
        );
        let count_params: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let total: u32 = conn.query_row(&count_sql, count_params.as_slice(), |row| {
            row.get::<_, i64>(0).map(|v| v as u32)
        })?;

        // 获取数据
        let offset = page * page_size;
        params.push(Box::new(page_size as i64));
        params.push(Box::new(offset as i64));

        let logs_pname = provider_name_coalesce("l", "p");
        let sql = format!(
            "SELECT l.request_id, l.provider_id, {logs_pname} as provider_name, l.app_type, l.model,
                    l.request_model, l.cost_multiplier,
                    l.input_tokens, l.output_tokens, l.cache_read_tokens, l.cache_creation_tokens,
                    l.input_cost_usd, l.output_cost_usd, l.cache_read_cost_usd, l.cache_creation_cost_usd, l.total_cost_usd,
                    l.is_streaming, l.latency_ms, l.first_token_ms, l.duration_ms,
                    l.status_code, l.error_message, l.created_at, l.data_source, l.pricing_model,
                    l.input_token_semantics
             FROM proxy_request_logs l
             LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type
             {where_clause}
             ORDER BY l.created_at DESC
             LIMIT ? OFFSET ?"
        );

        let mut stmt = conn.prepare(&sql)?;
        let params_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let rows = stmt.query_map(params_refs.as_slice(), row_to_request_log_detail)?;

        let mut logs = Vec::new();
        let mut pricing_cache = HashMap::new();

        for row in rows {
            let mut log = row?;
            Self::maybe_backfill_log_costs(&conn, &mut log, &mut pricing_cache)?;
            logs.push(log);
        }

        Ok(PaginatedLogs {
            data: logs,
            total,
            page,
            page_size,
        })
    }

    /// 获取单个请求详情
    pub fn get_request_detail(
        &self,
        request_id: &str,
    ) -> Result<Option<RequestLogDetail>, AppError> {
        let conn = lock_conn!(self.conn);

        let detail_pname = provider_name_coalesce("l", "p");
        let detail_sql = format!(
            "SELECT l.request_id, l.provider_id, {detail_pname} as provider_name, l.app_type, l.model,
                    l.request_model, l.cost_multiplier,
                    l.input_tokens, l.output_tokens, l.cache_read_tokens, l.cache_creation_tokens,
                    l.input_cost_usd, l.output_cost_usd, l.cache_read_cost_usd, l.cache_creation_cost_usd, l.total_cost_usd,
                    l.is_streaming, l.latency_ms, l.first_token_ms, l.duration_ms,
                    l.status_code, l.error_message, l.created_at, l.data_source, l.pricing_model,
                    l.input_token_semantics
             FROM proxy_request_logs l
             LEFT JOIN providers p ON l.provider_id = p.id AND l.app_type = p.app_type
             WHERE l.request_id = ?"
        );
        let result = conn.query_row(&detail_sql, [request_id], row_to_request_log_detail);

        match result {
            Ok(mut detail) => {
                let mut pricing_cache = HashMap::new();
                Self::maybe_backfill_log_costs(&conn, &mut detail, &mut pricing_cache)?;
                Ok(Some(detail))
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 一个应用下所有供应商今日 / 本月的本地花费与限额状态（供应商卡片用）。
    pub fn get_provider_spend_overview(
        &self,
        app_type: &str,
    ) -> Result<Vec<ProviderSpendStatus>, AppError> {
        let conn = lock_conn!(self.conn);
        provider_spend_overview_at(&conn, app_type, Local::now())
    }
}

/// 供应商卡片上的本地花费：今日 / 本月成本，以及 provider meta 中配置的限额。
///
/// 金额均为 6 位小数的 USD 字符串；只返回本月有用量、今日有请求或设置了限额的供应商。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSpendStatus {
    pub provider_id: String,
    pub today_usd: String,
    pub month_usd: String,
    pub today_requests: u64,
    /// 本月最后一条明细请求的时间（Unix 秒）；只有 rollup 用量时为 None。
    pub last_used_at: Option<i64>,
    pub daily_limit_usd: Option<String>,
    pub monthly_limit_usd: Option<String>,
    pub daily_exceeded: bool,
    pub monthly_exceeded: bool,
}

#[derive(Debug, Default)]
struct SpendTotals {
    today: f64,
    month: f64,
    today_requests: u64,
    last_used_at: Option<i64>,
    daily_limit: Option<f64>,
    monthly_limit: Option<f64>,
}

/// 解析 provider meta 中的 `limitDailyUsd` / `limitMonthlyUsd`。空串、非数字、
/// 非有限值和 <= 0 都视为未设置限额。
fn parse_limit_usd(value: Option<&serde_json::Value>) -> Option<f64> {
    let limit = match value? {
        serde_json::Value::String(text) => text.trim().parse::<f64>().ok()?,
        serde_json::Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    (limit.is_finite() && limit > 0.0).then_some(limit)
}

/// 按展示精度（6 位小数）比较：浮点累加的误差不能让刚好用满的限额判为未超出。
fn reaches_limit(usage: f64, limit: Option<f64>) -> bool {
    limit.is_some_and(|limit| (usage * 1e6).round() >= (limit * 1e6).round())
}

/// [`Database::get_provider_spend_overview`] 的实现，`now` 可注入以便测试。
///
/// app_type 精确匹配（不折叠 claude-desktop：它的供应商是独立的一组卡片）。明细与
/// rollup 都内连接 providers，会话导入的占位供应商（`_session` 等）因此不会出现。
fn provider_spend_overview_at(
    conn: &Connection,
    app_type: &str,
    now: DateTime<Local>,
) -> Result<Vec<ProviderSpendStatus>, AppError> {
    let today = now.date_naive();
    let month_first = today
        .with_day(1)
        .ok_or_else(|| AppError::Database(format!("无法计算月初: {today}")))?;
    let day_start = local_midnight_ts(today)?;
    let month_start = local_midnight_ts(month_first)?;

    let mut totals: BTreeMap<String, SpendTotals> = BTreeMap::new();

    let mut detail_stmt = conn.prepare(
        "SELECT l.provider_id,
                COALESCE(SUM(CASE WHEN l.created_at >= ?2
                    THEN CAST(l.total_cost_usd AS REAL) ELSE 0 END), 0),
                COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0),
                SUM(CASE WHEN l.created_at >= ?2 THEN 1 ELSE 0 END),
                MAX(l.created_at)
         FROM proxy_request_logs l
         JOIN providers p ON p.id = l.provider_id AND p.app_type = l.app_type
         WHERE l.app_type = ?1 AND l.created_at >= ?3
         GROUP BY l.provider_id",
    )?;
    let detail_rows = detail_stmt.query_map(params![app_type, day_start, month_start], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, f64>(1)?,
            row.get::<_, f64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, Option<i64>>(4)?,
        ))
    })?;
    for row in detail_rows {
        let (provider_id, today_cost, month_cost, today_requests, last_used_at) = row?;
        let entry = totals.entry(provider_id).or_default();
        entry.today += today_cost;
        entry.month += month_cost;
        entry.today_requests += today_requests.max(0) as u64;
        entry.last_used_at = last_used_at;
    }

    // rollup_and_prune 删除它聚合过的明细行，且保留期至少 30 天，所以 rollup 与明细
    // 不会覆盖同一天；`date < today` 只是防御性边界。
    let mut rollup_stmt = conn.prepare(
        "SELECT r.provider_id, COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0)
         FROM usage_daily_rollups r
         JOIN providers p ON p.id = r.provider_id AND p.app_type = r.app_type
         WHERE r.app_type = ?1 AND r.date >= ?2 AND r.date < ?3
         GROUP BY r.provider_id",
    )?;
    let rollup_rows = rollup_stmt.query_map(
        params![
            app_type,
            month_first.format("%Y-%m-%d").to_string(),
            today.format("%Y-%m-%d").to_string()
        ],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?)),
    )?;
    for row in rollup_rows {
        let (provider_id, month_cost) = row?;
        totals.entry(provider_id).or_default().month += month_cost;
    }

    let mut meta_stmt = conn.prepare("SELECT id, meta FROM providers WHERE app_type = ?1")?;
    let meta_rows = meta_stmt.query_map(params![app_type], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    for row in meta_rows {
        let (provider_id, meta) = row?;
        let Some(meta) = meta.and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok())
        else {
            continue;
        };
        let daily_limit = parse_limit_usd(meta.get("limitDailyUsd"));
        let monthly_limit = parse_limit_usd(meta.get("limitMonthlyUsd"));
        if daily_limit.is_none() && monthly_limit.is_none() {
            continue;
        }
        let entry = totals.entry(provider_id).or_default();
        entry.daily_limit = daily_limit;
        entry.monthly_limit = monthly_limit;
    }

    Ok(totals
        .into_iter()
        .map(|(provider_id, t)| ProviderSpendStatus {
            provider_id,
            today_usd: format!("{:.6}", t.today),
            month_usd: format!("{:.6}", t.month),
            today_requests: t.today_requests,
            last_used_at: t.last_used_at,
            daily_limit_usd: t.daily_limit.map(|limit| format!("{limit:.6}")),
            monthly_limit_usd: t.monthly_limit.map(|limit| format!("{limit:.6}")),
            daily_exceeded: reaches_limit(t.today, t.daily_limit),
            monthly_exceeded: reaches_limit(t.month, t.monthly_limit),
        })
        .collect())
}

/// 每百万 tokens 的单价（USD）。
#[derive(Clone)]
pub(crate) struct PricingInfo {
    pub(crate) input: rust_decimal::Decimal,
    pub(crate) output: rust_decimal::Decimal,
    pub(crate) cache_read: rust_decimal::Decimal,
    pub(crate) cache_creation: rust_decimal::Decimal,
}

impl PricingInfo {
    /// 各项单价都为 0：任何用量算出的成本都是 0。
    fn is_free(&self) -> bool {
        self.input.is_zero()
            && self.output.is_zero()
            && self.cache_read.is_zero()
            && self.cache_creation.is_zero()
    }
}

/// 按原样模型名缓存查价结果；`None` 表示确认查不到定价。未命中也要缓存：
/// 否则未定价模型的每一行都会重走一遍 candidates 精确/前缀查询。
type PricingCache = HashMap<String, Option<PricingInfo>>;

/// 一行用量按单价算出的成本：各分项是不含倍率的基础成本，`total` 已乘倍率。
pub(crate) struct ComputedCosts {
    pub(crate) input: rust_decimal::Decimal,
    pub(crate) output: rust_decimal::Decimal,
    pub(crate) cache_read: rust_decimal::Decimal,
    pub(crate) cache_creation: rust_decimal::Decimal,
    pub(crate) total: rust_decimal::Decimal,
}

/// 按单价计算一行用量的成本（不读写数据库）。
///
/// 与 CostCalculator::calculate_for_app 保持一致的计算逻辑：
/// 1. cache-inclusive 应用（Codex/Gemini/Grok Build）按行的 input_token_semantics
///    扣除缓存：历史行只含 cache read，新 total 行还含 cache write。
/// 2. Claude/Anthropic 的 input_tokens 已经是 fresh input，不能再次扣减
/// 3. 各项成本是基础成本（不含倍率），倍率只作用于最终总价
pub(crate) fn compute_log_costs(log: &RequestLogDetail, pricing: &PricingInfo) -> ComputedCosts {
    let multiplier = rust_decimal::Decimal::from_str(&log.cost_multiplier).unwrap_or_else(|e| {
        log::warn!(
            "历史用量倍率解析失败 request_id={}: {} - {e}",
            log.request_id,
            log.cost_multiplier
        );
        rust_decimal::Decimal::ONE
    });

    let million = rust_decimal::Decimal::from(1_000_000u64);
    let billable_input = billable_input_tokens(
        &log.app_type,
        log.input_token_semantics,
        log.input_tokens as u64,
        log.cache_read_tokens as u64,
        log.cache_creation_tokens as u64,
    );
    let input = rust_decimal::Decimal::from(billable_input) * pricing.input / million;
    let output = rust_decimal::Decimal::from(log.output_tokens as u64) * pricing.output / million;
    let cache_read =
        rust_decimal::Decimal::from(log.cache_read_tokens as u64) * pricing.cache_read / million;
    let cache_creation = rust_decimal::Decimal::from(log.cache_creation_tokens as u64)
        * pricing.cache_creation
        / million;
    // 总成本 = 基础成本之和 × 倍率
    let total = (input + output + cache_read + cache_creation) * multiplier;

    ComputedCosts {
        input,
        output,
        cache_read,
        cache_creation,
        total,
    }
}

#[cfg(test)]
thread_local! {
    /// 查价缓存未命中（真正查询定价表）的次数，供测试断言缓存效果。
    static PRICING_CACHE_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 回填候选行的查价键：查价规则只依赖这三列（见 `resolve_log_pricing`）。
type LogPricingKey = (Option<String>, String, Option<String>);

/// 待回填行的筛选条件：成本为 0 但有用量。
const MISSING_COST_WITH_USAGE_SQL: &str = "CAST(total_cost_usd AS REAL) <= 0
               AND (input_tokens > 0 OR output_tokens > 0
                    OR cache_read_tokens > 0 OR cache_creation_tokens > 0)";

impl Database {
    /// Recalculate stored zero-cost usage rows once pricing becomes available.
    pub(crate) fn backfill_missing_usage_costs(&self) -> Result<u64, AppError> {
        let conn = lock_conn!(self.conn);
        Self::backfill_missing_usage_costs_on_conn(&conn, None)
    }

    /// 仅回填指定 model_id 相关的零成本行；用于单条定价更新后的精准回填。
    pub(crate) fn backfill_missing_usage_costs_for_model(
        &self,
        model_id: &str,
    ) -> Result<u64, AppError> {
        let conn = lock_conn!(self.conn);
        Self::backfill_missing_usage_costs_on_conn(&conn, Some(model_id))
    }

    pub(crate) fn backfill_missing_usage_costs_on_conn(
        conn: &Connection,
        only_model_id: Option<&str>,
    ) -> Result<u64, AppError> {
        // 精准回填的行筛选必须与查价层共用 candidates 归一化：SQL 精确匹配会漏掉
        // 以原始别名落库的行（如 openrouter/anthropic/claude-sonnet-4.5:free），
        // 这些行查价时能归一化命中新定价，却在筛选层被挡掉，导致导入定价后
        // 历史成本要等下次全量回填才更新。误纳无害——查不到价的行会被跳过。
        let target = only_model_id.map(model_pricing_candidates);

        // 先按去重后的查价键解析一次定价：长期未定价的模型可能积累成千上万行，
        // 全部查不到价时无需加载任何行。
        let keys: Vec<LogPricingKey> = {
            let mut stmt = conn.prepare(&format!(
                "SELECT DISTINCT pricing_model, model, request_model
                 FROM proxy_request_logs
                 WHERE {MISSING_COST_WITH_USAGE_SQL}"
            ))?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut pricing_cache = PricingCache::new();
        let mut resolvable = std::collections::HashSet::new();
        for key in keys {
            let (pricing_model, model, request_model) = &key;
            if let Some(target) = &target {
                if !log_pricing_scope_matches(
                    model,
                    request_model.as_deref(),
                    pricing_model.as_deref(),
                    target,
                ) {
                    continue;
                }
            }
            let pricing = Self::resolve_log_pricing(
                conn,
                &mut pricing_cache,
                pricing_model.as_deref(),
                model,
                request_model.as_deref(),
            )?;
            // 单价全为 0（如 `:free` 模型）时任何行算出的总价都是 0，不会写库：
            // 不必为它加载行，否则免费模型的全部历史每次回填都要读一遍。
            if pricing.is_some_and(|pricing| !pricing.is_free()) {
                resolvable.insert(key);
            }
        }

        if resolvable.is_empty() {
            return Ok(0);
        }

        let mut logs = {
            let mut stmt = conn.prepare(&format!(
                "SELECT request_id, provider_id, NULL AS provider_name, app_type, model,
                        request_model, cost_multiplier,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        input_cost_usd, output_cost_usd, cache_read_cost_usd,
                        cache_creation_cost_usd, total_cost_usd, is_streaming, latency_ms,
                        first_token_ms, duration_ms, status_code, error_message, created_at,
                        data_source, pricing_model, input_token_semantics
                 FROM proxy_request_logs
                 WHERE {MISSING_COST_WITH_USAGE_SQL}"
            ))?;
            let rows = stmt.query_map([], row_to_request_log_detail)?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        // 精准回填的范围筛选已在查价键上完成：只保留键可解析的行。
        logs.retain(|log| {
            resolvable.contains(&(
                log.pricing_model.clone(),
                log.model.clone(),
                log.request_model.clone(),
            ))
        });

        if logs.is_empty() {
            return Ok(0);
        }

        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("启动用量成本回填事务失败: {e}")))?;

        let mut updated = 0u64;
        for log in &mut logs {
            if Self::maybe_backfill_log_costs(&tx, log, &mut pricing_cache)? {
                updated += 1;
            }
        }
        tx.commit()
            .map_err(|e| AppError::Database(format!("提交用量成本回填事务失败: {e}")))?;

        if updated > 0 {
            log::info!("已回填 {updated} 条缺失的用量成本");
        }

        Ok(updated)
    }

    /// 尝试为单条 log 补算成本字段。返回是否实际写入（true=已 UPDATE，false=跳过）。
    ///
    /// 能查到定价时总会把算出的成本写进 `log`（供列表/详情展示）；算出的总价
    /// 为 0（单价或倍率为 0）时不写库：这类行仍满足回填条件，写了也会在每次
    /// 回填时被重复 UPDATE。
    fn maybe_backfill_log_costs(
        conn: &Connection,
        log: &mut RequestLogDetail,
        pricing_cache: &mut PricingCache,
    ) -> Result<bool, AppError> {
        let existing_cost = rust_decimal::Decimal::from_str(&log.total_cost_usd)
            .unwrap_or(rust_decimal::Decimal::ZERO);
        let has_cost = existing_cost > rust_decimal::Decimal::ZERO;
        let has_usage = log.input_tokens > 0
            || log.output_tokens > 0
            || log.cache_read_tokens > 0
            || log.cache_creation_tokens > 0;

        if has_cost || !has_usage {
            return Ok(false);
        }

        let Some(pricing) = Self::resolve_log_pricing(
            conn,
            pricing_cache,
            log.pricing_model.as_deref(),
            &log.model,
            log.request_model.as_deref(),
        )?
        else {
            return Ok(false);
        };
        let costs = compute_log_costs(log, &pricing);

        // 与 UsageLogger::log_request 一样保留完整精度：若四舍五入到 6 位，
        // 低于 $0.0000005 的请求会被写成 0，永远留在待回填集合里被反复 UPDATE。
        log.input_cost_usd = costs.input.to_string();
        log.output_cost_usd = costs.output.to_string();
        log.cache_read_cost_usd = costs.cache_read.to_string();
        log.cache_creation_cost_usd = costs.cache_creation.to_string();
        log.total_cost_usd = costs.total.to_string();

        if costs.total.is_zero() {
            return Ok(false);
        }

        conn.execute(
            "UPDATE proxy_request_logs
             SET input_cost_usd = ?1,
                 output_cost_usd = ?2,
                 cache_read_cost_usd = ?3,
                 cache_creation_cost_usd = ?4,
                 total_cost_usd = ?5
             WHERE request_id = ?6",
            params![
                log.input_cost_usd,
                log.output_cost_usd,
                log.cache_read_cost_usd,
                log.cache_creation_cost_usd,
                log.total_cost_usd,
                log.request_id
            ],
        )
        .map_err(|e| AppError::Database(format!("更新请求成本失败: {e}")))?;

        Ok(true)
    }

    fn get_model_pricing_cached(
        conn: &Connection,
        cache: &mut PricingCache,
        model: &str,
    ) -> Result<Option<PricingInfo>, AppError> {
        if let Some(cached) = cache.get(model) {
            return Ok(cached.clone());
        }

        #[cfg(test)]
        PRICING_CACHE_MISSES.with(|misses| misses.set(misses.get() + 1));

        let pricing = match find_model_pricing_row(conn, model)? {
            Some((input, output, cache_read, cache_creation)) => Some(PricingInfo {
                input: rust_decimal::Decimal::from_str(&input)
                    .map_err(|e| AppError::Database(format!("解析输入价格失败: {e}")))?,
                output: rust_decimal::Decimal::from_str(&output)
                    .map_err(|e| AppError::Database(format!("解析输出价格失败: {e}")))?,
                cache_read: rust_decimal::Decimal::from_str(&cache_read)
                    .map_err(|e| AppError::Database(format!("解析缓存读取价格失败: {e}")))?,
                cache_creation: rust_decimal::Decimal::from_str(&cache_creation)
                    .map_err(|e| AppError::Database(format!("解析缓存写入价格失败: {e}")))?,
            }),
            None => None,
        };

        cache.insert(model.to_string(), pricing.clone());
        Ok(pricing)
    }

    /// 按一行日志的三个模型列解析回填用的定价。
    fn resolve_log_pricing(
        conn: &Connection,
        cache: &mut PricingCache,
        pricing_model: Option<&str>,
        model: &str,
        request_model: Option<&str>,
    ) -> Result<Option<PricingInfo>, AppError> {
        // 写入时的计价基准已落库（v11+）：回填只按它重算，找不到就保持 0 成本
        // 等补价。不能换用 model/request_model 猜——路由接管 + request 计价模式下
        // 三者可能各不相同（model=上游回显、request_model=客户端别名、
        // pricing_model=实际出站模型），换基准会按错误价格永久固化。
        // 占位符（"" = 未计价错误行 / "unknown"）视同缺失，走历史行逻辑。
        if let Some(pricing_model) = pricing_model.filter(|pm| !is_placeholder_pricing_model(pm)) {
            return Self::get_model_pricing_cached(conn, cache, pricing_model);
        }

        if let Some(pricing) = Self::get_model_pricing_cached(conn, cache, model)? {
            return Ok(Some(pricing));
        }

        // 仅当 model 列是占位符（解析失败留下的 ""/"unknown" 等）时才回退到
        // request_model 定价。model 是真实模型名但缺定价时必须保持 0 成本等待
        // 补价：路由接管下 request_model 是客户端别名（如 claude-sonnet-4-6），
        // 按别名回填会把真实上游模型的 tokens 按错误价格永久固化（行一旦有成本
        // 就不再进入回填范围）。
        if !is_placeholder_pricing_model(model) {
            return Ok(None);
        }

        let Some(request_model) = request_model else {
            return Ok(None);
        };
        if request_model == model {
            return Ok(None);
        }

        Self::get_model_pricing_cached(conn, cache, request_model)
    }
}

/// 用过却查不到定价的模型：这些请求的成本一直记为 0，Dashboard 合计因此偏低。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpricedModel {
    /// 回填查价用的原样模型名（见 [`log_pricing_basis`]）。
    pub model: String,
    /// 查价层精确匹配的归一化 ID：按它新增定价即可命中这些行。
    pub pricing_id: String,
    pub app_types: Vec<String>,
    pub request_count: u64,
    /// 缓存归一化后的 input + output + cache read + cache write。
    pub total_tokens: u64,
    pub last_seen: i64,
}

/// 未定价模型列表的条数上限（按 tokens 降序截断）。
const UNPRICED_MODELS_LIMIT: usize = 50;

/// 一行日志回填时按哪个模型名查价，与 [`Database::resolve_log_pricing`] 同规则：
/// 非占位的 pricing_model 优先；否则非占位的 model；model 也是占位符时才用
/// 与之不同的 request_model。`None` = 这行没有可用的计价基准。
fn log_pricing_basis<'a>(
    pricing_model: Option<&'a str>,
    model: &'a str,
    request_model: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(pricing_model) = pricing_model.filter(|pm| !is_placeholder_pricing_model(pm)) {
        return Some(pricing_model);
    }
    if !is_placeholder_pricing_model(model) {
        return Some(model);
    }
    request_model.filter(|request_model| *request_model != model)
}

impl Database {
    /// 列出成功请求用过、至今仍查不到定价的模型。
    ///
    /// 行筛选与回填相同（成本 ≤ 0 且有用量），另外排除失败请求、倍率为 0 的行
    /// 和被 proxy 行去重的会话行，与前端 `isUnpricedUsage` 同口径。已能查到定价、
    /// 只是还没回填的模型不算缺价。超出明细保留期的行已汇总进日表，成本在汇总
    /// 时固定，不在此列。同一归一化 ID 的模型合并为一项（大小写、路由前缀不同
    /// 的写法补一次价即可全部命中）。
    pub fn get_unpriced_models(&self) -> Result<Vec<UnpricedModel>, AppError> {
        #[derive(Default)]
        struct Usage {
            app_types: std::collections::BTreeSet<String>,
            request_count: u64,
            total_tokens: u64,
            last_seen: i64,
        }

        impl Usage {
            fn add(&mut self, other: Usage) {
                self.app_types.extend(other.app_types);
                self.request_count += other.request_count;
                self.total_tokens += other.total_tokens;
                self.last_seen = self.last_seen.max(other.last_seen);
            }
        }

        let conn = lock_conn!(self.conn);
        let effective = effective_usage_log_filter("l");
        let fresh_input = fresh_input_sql("l");
        let sql = format!(
            "SELECT l.pricing_model, l.model, l.request_model, l.app_type, COUNT(*),
                    COALESCE(SUM({fresh_input} + l.output_tokens
                                 + l.cache_read_tokens + l.cache_creation_tokens), 0),
                    MAX(l.created_at)
             FROM proxy_request_logs l
             WHERE l.status_code >= 200 AND l.status_code < 300
               AND CAST(l.total_cost_usd AS REAL) <= 0
               AND CAST(l.cost_multiplier AS REAL) != 0
               AND (l.input_tokens > 0 OR l.output_tokens > 0
                    OR l.cache_read_tokens > 0 OR l.cache_creation_tokens > 0)
               AND {effective}
             GROUP BY l.pricing_model, l.model, l.request_model, l.app_type"
        );
        type GroupRow = (
            Option<String>,
            String,
            Option<String>,
            String,
            i64,
            i64,
            i64,
        );
        let groups: Vec<GroupRow> = {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            })?;
            rows.collect::<Result<_, _>>()?
        };

        // 计价基准 -> 归一化 ID；None = 已有定价或没有可用的 ID。
        let mut pricing_ids: HashMap<String, Option<String>> = HashMap::new();
        let mut by_basis: HashMap<String, (String, Usage)> = HashMap::new();
        for (pricing_model, model, request_model, app_type, count, tokens, last_seen) in groups {
            let Some(basis) =
                log_pricing_basis(pricing_model.as_deref(), &model, request_model.as_deref())
            else {
                continue;
            };
            let pricing_id = match pricing_ids.get(basis) {
                Some(cached) => cached.clone(),
                None => {
                    let candidates = model_pricing_candidates(basis);
                    let pricing_id = match candidates.first() {
                        Some(id) if find_model_pricing_row(&conn, basis)?.is_none() => {
                            Some(id.clone())
                        }
                        _ => None,
                    };
                    pricing_ids.insert(basis.to_string(), pricing_id.clone());
                    pricing_id
                }
            };
            let Some(pricing_id) = pricing_id else {
                continue;
            };
            by_basis
                .entry(basis.to_string())
                .or_insert_with(|| (pricing_id, Usage::default()))
                .1
                .add(Usage {
                    app_types: std::iter::once(app_type).collect(),
                    request_count: count.max(0) as u64,
                    total_tokens: tokens.max(0) as u64,
                    last_seen,
                });
        }
        drop(conn);

        // 同一 ID 下 tokens 最多的写法作为展示名。
        let mut bases: Vec<(String, (String, Usage))> = by_basis.into_iter().collect();
        bases.sort_by(|(a_basis, (_, a)), (b_basis, (_, b))| {
            b.total_tokens
                .cmp(&a.total_tokens)
                .then_with(|| a_basis.cmp(b_basis))
        });
        let mut merged: Vec<(String, String, Usage)> = Vec::new();
        let mut index_by_id: HashMap<String, usize> = HashMap::new();
        for (basis, (pricing_id, usage)) in bases {
            match index_by_id.get(&pricing_id) {
                Some(&index) => merged[index].2.add(usage),
                None => {
                    index_by_id.insert(pricing_id.clone(), merged.len());
                    merged.push((basis, pricing_id, usage));
                }
            }
        }

        merged.sort_by(|(_, a_id, a), (_, b_id, b)| {
            b.total_tokens
                .cmp(&a.total_tokens)
                .then_with(|| b.last_seen.cmp(&a.last_seen))
                .then_with(|| a_id.cmp(b_id))
        });
        merged.truncate(UNPRICED_MODELS_LIMIT);

        Ok(merged
            .into_iter()
            .map(|(model, pricing_id, usage)| UnpricedModel {
                model,
                pricing_id,
                app_types: usage.app_types.into_iter().collect(),
                request_count: usage.request_count,
                total_tokens: usage.total_tokens,
                last_seen: usage.last_seen,
            })
            .collect())
    }
}

/// 一个 Claude Code / Codex / Gemini CLI 会话的用量汇总（会话管理详情头部展示）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUsageSummary {
    pub request_count: u64,
    /// 缓存归一化后的 fresh input（与 Dashboard 同口径）。
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub total_cost_usd: String,
    /// 用到的模型，按 tokens 降序，最多 [`SESSION_USAGE_MAX_MODELS`] 个。
    pub models: Vec<String>,
    pub first_at: Option<i64>,
    pub last_at: Option<i64>,
    /// 有成功且有用量、倍率非 0、回填后成本仍为 0 的请求（与前端
    /// `isUnpricedUsage` 同口径），且按当前定价仍查不到价：总成本因此偏低。
    pub has_unpriced: bool,
}

const SESSION_ID_MAX_LEN: usize = 200;
const SESSION_USAGE_MAX_MODELS: usize = 5;

const GEMINI_PROXY_SESSION_PREFIX: &str = "gemini_";

/// Gemini proxy 行被会话日志导入器认领后的会话 ID。
///
/// 前缀把已认领的行与代理随机生成的会话 ID 区分开（与 Codex 的 `codex_` 前缀同理）。
pub(crate) fn gemini_proxy_session_id(session_id: &str) -> String {
    format!("{GEMINI_PROXY_SESSION_PREFIX}{session_id}")
}

/// 该 Gemini proxy 行是否已被某个会话认领（见 [`gemini_proxy_session_id`]）。
pub(crate) fn is_claimed_gemini_proxy_session(session_id: Option<&str>) -> bool {
    session_id.is_some_and(|id| id.starts_with(GEMINI_PROXY_SESSION_PREFIX))
}

/// 会话管理的 providerId -> 用量日志的 app_type。只有这些应用的用量行带着与
/// 会话管理相同的会话 ID（会话日志导入与代理请求头都取自同一个 ID）。
fn session_usage_app_type(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        "claude" => Some("claude"),
        "codex" => Some("codex"),
        "gemini" => Some("gemini"),
        _ => None,
    }
}

/// 一行用量是否“有用量却没算出成本”，镜像前端 `isUnpricedUsage`。
fn is_unpriced_usage(log: &RequestLogDetail) -> bool {
    let has_usage = log.input_tokens > 0
        || log.output_tokens > 0
        || log.cache_read_tokens > 0
        || log.cache_creation_tokens > 0;
    let zero_multiplier = rust_decimal::Decimal::from_str(log.cost_multiplier.trim())
        .is_ok_and(|multiplier| multiplier.is_zero());
    (200..300).contains(&log.status_code)
        && has_usage
        && !zero_multiplier
        && rust_decimal::Decimal::from_str(&log.total_cost_usd).is_ok_and(|cost| cost.is_zero())
}

impl Database {
    /// 汇总一个会话的用量与估算成本；该会话没有任何用量行时返回 `None`。
    ///
    /// Codex 代理行的会话 ID 带 `codex_` 前缀（见 `proxy::session`），会话日志行
    /// 是原始 thread id，两者合并。Gemini CLI 的代理请求不带会话 ID，proxy 行起初
    /// 只有随机生成的 ID；会话日志导入器丢弃与 proxy 行重复的消息时，把那行 proxy
    /// 认领到该会话（会话 ID 改写为 [`gemini_proxy_session_id`]，见
    /// `session_usage_gemini`），这里同样合并。与本会话 proxy 行重复的会话日志行
    /// 只计一次。去重只认本会话的 proxy 行：未归属任何会话的 proxy 行（客户端没带
    /// 会话 ID、也还没被认领）的会话 ID 是随机生成的，若按全局口径去重，会话日志行
    /// 会被这些不属于本会话的 proxy 行吃掉，本会话就少计。零成本行先按当前定价补算
    /// （与请求日志列表相同，会写回数据库）。超出明细保留期的请求已汇总进日表、
    /// 不带会话 ID，不计入。
    pub fn get_session_usage(
        &self,
        app_type: &str,
        session_id: &str,
    ) -> Result<Option<SessionUsageSummary>, AppError> {
        let Some(app_type) = session_usage_app_type(app_type) else {
            return Err(AppError::InvalidInput(format!(
                "不支持按会话统计用量的应用: {app_type}"
            )));
        };
        if session_id.trim().is_empty() || session_id.len() > SESSION_ID_MAX_LEN {
            return Err(AppError::InvalidInput(format!(
                "会话 ID 无效: 不能为空且不超过 {SESSION_ID_MAX_LEN} 个字符"
            )));
        }
        let proxy_session_id = match app_type {
            "codex" => format!("codex_{session_id}"),
            "gemini" => gemini_proxy_session_id(session_id),
            _ => session_id.to_string(),
        };

        let conn = lock_conn!(self.conn);
        let effective = usage_log_dedup_filter("l", "AND proxy_dedup.session_id IN (?2, ?3)");
        let mut logs = {
            let mut stmt = conn.prepare(&format!(
                "SELECT l.request_id, l.provider_id, NULL AS provider_name, l.app_type, l.model,
                        l.request_model, l.cost_multiplier,
                        l.input_tokens, l.output_tokens, l.cache_read_tokens, l.cache_creation_tokens,
                        l.input_cost_usd, l.output_cost_usd, l.cache_read_cost_usd,
                        l.cache_creation_cost_usd, l.total_cost_usd, l.is_streaming, l.latency_ms,
                        l.first_token_ms, l.duration_ms, l.status_code, l.error_message, l.created_at,
                        l.data_source, l.pricing_model, l.input_token_semantics
                 FROM proxy_request_logs l
                 WHERE l.app_type = ?1
                   AND l.session_id IN (?2, ?3)
                   AND {effective}"
            ))?;
            let rows = stmt.query_map(
                params![app_type, session_id, proxy_session_id],
                row_to_request_log_detail,
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if logs.is_empty() {
            return Ok(None);
        }

        // 补算可能写回多行：放进一个事务，避免逐行提交。
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("启动会话用量补算事务失败: {e}")))?;
        let mut pricing_cache = PricingCache::new();
        let mut has_unpriced = false;
        for log in &mut logs {
            Self::maybe_backfill_log_costs(&tx, log, &mut pricing_cache)?;
            // 单价全为 0 的模型（如 `:free`）已有定价，只是免费：不算缺价，与
            // `get_unpriced_models` 一致。查价结果已在缓存里，不会再查库。
            if !has_unpriced && is_unpriced_usage(log) {
                has_unpriced = Self::resolve_log_pricing(
                    &tx,
                    &mut pricing_cache,
                    log.pricing_model.as_deref(),
                    &log.model,
                    log.request_model.as_deref(),
                )?
                .is_none();
            }
        }
        tx.commit()
            .map_err(|e| AppError::Database(format!("提交会话用量补算事务失败: {e}")))?;
        drop(conn);

        let mut total_cost = rust_decimal::Decimal::ZERO;
        let mut model_tokens: HashMap<&str, u64> = HashMap::new();
        let mut summary = SessionUsageSummary {
            request_count: logs.len() as u64,
            first_at: logs.iter().map(|log| log.created_at).min(),
            last_at: logs.iter().map(|log| log.created_at).max(),
            has_unpriced,
            ..Default::default()
        };
        for log in &logs {
            let input = billable_input_tokens(
                &log.app_type,
                log.input_token_semantics,
                log.input_tokens as u64,
                log.cache_read_tokens as u64,
                log.cache_creation_tokens as u64,
            );
            let output = log.output_tokens as u64;
            let cache_read = log.cache_read_tokens as u64;
            let cache_creation = log.cache_creation_tokens as u64;
            summary.input_tokens += input;
            summary.output_tokens += output;
            summary.cache_read_tokens += cache_read;
            summary.cache_creation_tokens += cache_creation;
            total_cost += rust_decimal::Decimal::from_str(&log.total_cost_usd)
                .unwrap_or(rust_decimal::Decimal::ZERO);

            let model = [
                log.pricing_model.as_deref(),
                Some(log.model.as_str()),
                log.request_model.as_deref(),
            ]
            .into_iter()
            .flatten()
            .find(|model| !is_placeholder_pricing_model(model));
            if let Some(model) = model {
                *model_tokens.entry(model).or_default() +=
                    input + output + cache_read + cache_creation;
            }
        }

        let mut models: Vec<(&str, u64)> = model_tokens.into_iter().collect();
        models.sort_by(|(a_model, a_tokens), (b_model, b_tokens)| {
            b_tokens.cmp(a_tokens).then_with(|| a_model.cmp(b_model))
        });
        summary.models = models
            .into_iter()
            .take(SESSION_USAGE_MAX_MODELS)
            .map(|(model, _)| model.to_string())
            .collect();
        summary.total_cost_usd = total_cost.normalize().to_string();

        Ok(Some(summary))
    }
}

pub(crate) fn find_model_pricing(conn: &Connection, model_id: &str) -> Option<ModelPricing> {
    find_model_pricing_row(conn, model_id)
        .ok()
        .flatten()
        .and_then(|(input, output, cache_read, cache_creation)| {
            ModelPricing::from_strings(&input, &output, &cache_read, &cache_creation).ok()
        })
}

pub(crate) fn find_model_pricing_row(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    let candidates = model_pricing_candidates(model_id);
    if candidates.is_empty() {
        return Ok(None);
    }

    for candidate in &candidates {
        if let Some(row) = query_model_pricing_exact(conn, candidate)? {
            return Ok(Some(row));
        }
    }

    for candidate in &candidates {
        if should_try_pricing_prefix_match(candidate) {
            if let Some(row) = query_model_pricing_prefix(conn, candidate)? {
                return Ok(Some(row));
            }
        }
    }

    Ok(None)
}

/// 精准回填的行筛选：log 的任一模型字段归一化后与目标模型的 candidates 相交，
/// 或可按查价层的前缀规则命中目标，即视为相关。镜像 find_model_pricing_row 的
/// 匹配语义，宁可误纳（后续查价会兜底）不可漏筛。
fn log_pricing_scope_matches(
    model: &str,
    request_model: Option<&str>,
    pricing_model: Option<&str>,
    target_candidates: &[String],
) -> bool {
    [Some(model), request_model, pricing_model]
        .into_iter()
        .flatten()
        .any(|field| {
            model_pricing_candidates(field).iter().any(|candidate| {
                target_candidates.iter().any(|target| {
                    target == candidate
                        || (should_try_pricing_prefix_match(candidate)
                            && target
                                .strip_prefix(candidate.as_str())
                                .is_some_and(|rest| rest.starts_with('-')))
                })
            })
        })
}

pub(crate) fn is_placeholder_pricing_model(model_id: &str) -> bool {
    let normalized = model_id.trim().to_ascii_lowercase();
    normalized.is_empty() || matches!(normalized.as_str(), "unknown" | "null" | "none")
}

fn query_model_pricing_exact(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id = ?1",
        [model_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(format!("查询模型定价失败: {e}")))
}

fn query_model_pricing_prefix(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    // candidate 里的 '_' / '%' 是模型名的字面字符，不能当 LIKE 通配符。
    let pattern = format!("{}-%", escape_like(model_id));
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id LIKE ?1 ESCAPE '\\'
         ORDER BY LENGTH(model_id) ASC
         LIMIT 1",
        [pattern],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(format!("查询模型前缀定价失败: {e}")))
}

fn model_pricing_candidates(model_id: &str) -> Vec<String> {
    let cleaned = clean_model_id_for_pricing(model_id);
    if is_placeholder_pricing_model(&cleaned) {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    let mut queue = vec![cleaned];

    while let Some(candidate) = queue.pop() {
        if !push_unique_candidate(&mut candidates, candidate.clone()) {
            continue;
        }

        if let Some(stripped) = strip_known_model_namespace(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_claude_desktop_non_anthropic_prefix(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_bedrock_model_version_suffix(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_model_date_suffix(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_reasoning_effort_suffix(&candidate) {
            queue.push(stripped);
        }
        if candidate.starts_with("claude-") && candidate.contains('.') {
            queue.push(candidate.replace('.', "-"));
        }
    }

    candidates
}

/// 定价表 `model_id` 的规范形式：查价层只会用这种归一化形式精确匹配，
/// 原样保存的 ID（大小写、路由前缀、`:free` 后缀等）永远命中不了。
///
/// 前端 `normalizeModelIdForPricing`（`src/components/usage/ModelsDevPickerDialog.tsx`）
/// 实现同一规则，两边必须保持一致。
pub(crate) fn normalize_pricing_model_id(raw: &str) -> String {
    clean_model_id_for_pricing(raw)
}

fn clean_model_id_for_pricing(model_id: &str) -> String {
    let normalized = model_id
        .rsplit_once('/')
        .map_or(model_id, |(_, r)| r)
        .split(':')
        .next()
        .unwrap_or(model_id)
        .trim()
        .replace('@', "-")
        .to_ascii_lowercase();

    normalized
        .trim_end_matches(crate::claude_desktop_config::ONE_M_CONTEXT_MARKER)
        .trim()
        .to_string()
}

fn push_unique_candidate(candidates: &mut Vec<String>, candidate: String) -> bool {
    if candidate.is_empty() || candidates.iter().any(|existing| existing == &candidate) {
        return false;
    }
    candidates.push(candidate);
    true
}

fn strip_known_model_namespace(model_id: &str) -> Option<String> {
    if let Some(pos) = model_id.rfind("claude-") {
        if pos > 0 {
            return Some(model_id[pos..].to_string());
        }
    }

    for marker in [
        "openai.",
        "anthropic.",
        "google.",
        "moonshot.",
        "moonshotai.",
        "bedrock.",
        "global.",
    ] {
        if let Some(stripped) = model_id.strip_prefix(marker) {
            return Some(stripped.to_string());
        }
    }

    None
}

fn strip_claude_desktop_non_anthropic_prefix(model_id: &str) -> Option<String> {
    const NON_ANTHROPIC_MARKERS: &[&str] = &[
        "abab",
        "ark-code",
        "arctic",
        "astron",
        "codex",
        "command-r",
        "deepseek",
        "doubao",
        "ernie",
        "gemini",
        "gemma",
        "glm",
        "gpt",
        "grok",
        "hermes",
        "hy3",
        "hunyuan",
        "jamba",
        "kimi",
        "lfm",
        "llama",
        "longcat",
        "mercury",
        "mimo",
        "minimax",
        "mistral",
        "mixtral",
        "moonshot",
        "nemotron",
        "nova-",
        "openai",
        "qianfan",
        "qwen",
        "seed-",
        "solar",
        "stepfun",
    ];

    let rest = model_id.strip_prefix("claude-")?;
    NON_ANTHROPIC_MARKERS
        .iter()
        .any(|marker| rest.starts_with(marker))
        .then(|| rest.to_string())
}

fn strip_bedrock_model_version_suffix(model_id: &str) -> Option<String> {
    let (base, suffix) = model_id.rsplit_once("-v")?;
    (!base.is_empty() && !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        .then(|| base.to_string())
}

fn strip_model_date_suffix(model_id: &str) -> Option<String> {
    let bytes = model_id.as_bytes();
    if bytes.len() > 11 {
        let start = bytes.len() - 11;
        let suffix = &bytes[start..];
        let is_iso_date = suffix[0] == b'-'
            && suffix[1..5].iter().all(|b| b.is_ascii_digit())
            && suffix[5] == b'-'
            && suffix[6..8].iter().all(|b| b.is_ascii_digit())
            && suffix[8] == b'-'
            && suffix[9..11].iter().all(|b| b.is_ascii_digit());
        if is_iso_date {
            return Some(model_id[..start].to_string());
        }
    }

    let (base, suffix) = model_id.rsplit_once('-')?;
    if base.is_empty() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // 8 位 YYYYMMDD（如 -20250615；OpenAI / Claude / 通义千问等）。
    if suffix.len() == 8 {
        return Some(base.to_string());
    }
    // 6 位 YYMMDD（如 -260628；火山方舟 doubao-seed-*、部分国产厂商）。
    // 6 位比 8 位更易误伤非日期尾巴（如 -123456 的版本号），故额外校验
    // 月 01-12、日 01-31 才剥离；剥不动时退回 None 由上层精确匹配兜底。
    if suffix.len() == 6 {
        let month: u32 = suffix[2..4].parse().unwrap_or(0);
        let day: u32 = suffix[4..6].parse().unwrap_or(0);
        if (1..=12).contains(&month) && (1..=31).contains(&day) {
            return Some(base.to_string());
        }
    }
    None
}

fn strip_reasoning_effort_suffix(model_id: &str) -> Option<String> {
    for suffix in ["-minimal", "-low", "-medium", "-high", "-xhigh"] {
        if let Some(stripped) = model_id.strip_suffix(suffix) {
            if !stripped.is_empty() {
                return Some(stripped.to_string());
            }
        }
    }
    None
}

fn should_try_pricing_prefix_match(model_id: &str) -> bool {
    let dash_count = model_id.matches('-').count();

    if model_id.starts_with("claude-") {
        return dash_count >= 3;
    }

    if ["o1", "o3", "o4", "o5"]
        .iter()
        .any(|prefix| model_id.starts_with(prefix))
    {
        return dash_count >= 1;
    }

    const PREFIX_MATCH_FAMILIES: &[&str] = &[
        "gpt-",
        "gemini-",
        "deepseek-",
        "qwen-",
        "glm-",
        "kimi-",
        "minimax-",
    ];

    PREFIX_MATCH_FAMILIES
        .iter()
        .any(|prefix| model_id.starts_with(prefix))
        && dash_count >= 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_TOTAL;

    /// 回填按完整 Decimal 精度落库，按数值而非字符串格式比较成本。
    #[track_caller]
    fn assert_cost_eq(actual: &str, expected: &str) {
        let actual_value =
            rust_decimal::Decimal::from_str(actual).expect("stored cost should be a decimal");
        let expected_value =
            rust_decimal::Decimal::from_str(expected).expect("expected cost should be a decimal");
        assert_eq!(actual_value, expected_value, "cost {actual} != {expected}");
    }

    fn local_ts(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> i64 {
        match Local.with_ymd_and_hms(year, month, day, hour, minute, second) {
            chrono::LocalResult::Single(dt) => dt.timestamp(),
            chrono::LocalResult::Ambiguous(earliest, _) => earliest.timestamp(),
            chrono::LocalResult::None => panic!("valid local datetime"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_usage_log(
        conn: &Connection,
        request_id: &str,
        app_type: &str,
        provider_id: &str,
        model: &str,
        data_source: &str,
        created_at: i64,
        input_tokens: i64,
        output_tokens: i64,
        cache_read_tokens: i64,
        cache_creation_tokens: i64,
        status_code: i64,
        total_cost_usd: &str,
    ) -> Result<(), AppError> {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, '0', '0', '0', '0', ?, 100, ?, ?, ?)",
            params![
                request_id,
                provider_id,
                app_type,
                model,
                model,
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                total_cost_usd,
                status_code,
                created_at,
                data_source
            ],
        )?;
        Ok(())
    }

    fn create_legacy_nullable_logs_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute(
            "CREATE TABLE proxy_request_logs (
                request_id TEXT PRIMARY KEY,
                app_type TEXT NOT NULL,
                model TEXT NOT NULL,
                input_tokens INTEGER NOT NULL,
                output_tokens INTEGER NOT NULL,
                cache_read_tokens INTEGER NOT NULL,
                cache_creation_tokens INTEGER NOT NULL,
                status_code INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                data_source TEXT
            )",
            [],
        )?;
        Ok(())
    }

    #[test]
    fn session_snapshot_supersedes_rules() {
        let existing = ExistingSessionRow {
            data_source: "session_log".to_string(),
            model: "claude-opus-4-7".to_string(),
            input_tokens: 3,
            output_tokens: 26,
            cache_read_tokens: 5000,
            cache_creation_tokens: 10000,
        };
        let key = |model, output_tokens, cache_read_tokens| DedupKey {
            app_type: "claude",
            model,
            input_tokens: 3,
            output_tokens,
            cache_read_tokens,
            cache_creation_tokens: 10000,
            created_at: 1000,
        };

        // 最终快照：output 变大 → 覆盖
        assert!(session_snapshot_supersedes(
            &existing,
            &key("claude-opus-4-7", 1349, 5000),
            "session_log"
        ));
        // 完全相同 → 不覆盖（避免无意义 UPDATE / 通知）
        assert!(!session_snapshot_supersedes(
            &existing,
            &key("claude-opus-4-7", 26, 5000),
            "session_log"
        ));
        // output 更小 → 永不降级
        assert!(!session_snapshot_supersedes(
            &existing,
            &key("claude-opus-4-7", 1, 9000),
            "session_log"
        ));
        // output 不变但其他维度或模型变化 → 覆盖
        assert!(session_snapshot_supersedes(
            &existing,
            &key("claude-opus-4-7", 26, 6000),
            "session_log"
        ));
        assert!(session_snapshot_supersedes(
            &existing,
            &key("claude-opus-4-8", 26, 5000),
            "session_log"
        ));
        // 来源不同（含 proxy 行）→ 永不覆盖
        assert!(!session_snapshot_supersedes(
            &existing,
            &key("claude-opus-4-7", 1349, 5000),
            "gemini_session"
        ));
        let proxy_row = ExistingSessionRow {
            data_source: "proxy".to_string(),
            ..existing
        };
        assert!(!session_snapshot_supersedes(
            &proxy_row,
            &key("claude-opus-4-7", 1349, 5000),
            "session_log"
        ));
    }

    #[test]
    fn find_existing_row_maps_null_data_source_to_proxy() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        create_legacy_nullable_logs_table(&conn)?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, app_type, model, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source
            ) VALUES ('session:legacy', 'claude', 'claude-opus-4-7', 10, 2, 1, 4, 200, 1000, NULL)",
            [],
        )?;

        assert_eq!(
            find_existing_row(&conn, "session:legacy")?,
            Some(ExistingSessionRow {
                data_source: "proxy".to_string(),
                model: "claude-opus-4-7".to_string(),
                input_tokens: 10,
                output_tokens: 2,
                cache_read_tokens: 1,
                cache_creation_tokens: 4,
            })
        );
        assert_eq!(find_existing_row(&conn, "session:missing")?, None);

        Ok(())
    }

    #[test]
    fn test_effective_filter_keeps_legacy_null_data_source_proxy_rows() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        create_legacy_nullable_logs_table(&conn)?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, app_type, model, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source
            ) VALUES ('legacy-proxy', 'codex', 'gpt-5.5', 10, 2, 1, 0, 200, 1000, NULL)",
            [],
        )?;

        let filter = effective_usage_log_filter("l");
        let sql = format!("SELECT COUNT(*) FROM proxy_request_logs l WHERE {filter}");
        let count: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
        assert_eq!(count, 1);

        Ok(())
    }

    #[test]
    fn test_matching_proxy_log_treats_legacy_null_data_source_as_proxy() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        create_legacy_nullable_logs_table(&conn)?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, app_type, model, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source
            ) VALUES ('legacy-proxy', 'codex', 'gpt-5.5', 10, 2, 1, 0, 200, 1000, NULL)",
            [],
        )?;

        let key = DedupKey {
            app_type: "codex",
            model: "gpt-5.5",
            input_tokens: 10,
            output_tokens: 2,
            cache_read_tokens: 1,
            cache_creation_tokens: 0,
            created_at: 1000,
        };
        assert!(has_matching_proxy_usage_log(&conn, &key)?);

        Ok(())
    }

    #[test]
    fn rolled_up_day_check_uses_pk_index() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);

        let plan = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {ROLLED_UP_DAY_EXISTS_SQL}"))?
            .query_map(params!["claude", 0i64], |row| row.get::<_, String>(3))?
            .collect::<Result<Vec<_>, _>>()?;
        assert!(
            plan.iter().any(|detail| {
                detail.starts_with("SEARCH usage_daily_rollups")
                    && detail.contains("sqlite_autoindex_usage_daily_rollups_1")
                    && detail.contains("(date=? AND app_type=?)")
            }),
            "expected a primary-key search: {plan:?}"
        );
        assert!(
            !plan
                .iter()
                .any(|detail| detail.starts_with("SCAN usage_daily_rollups")),
            "unexpected scan: {plan:?}"
        );

        let noon = local_ts(2026, 6, 10, 12, 0, 0);
        assert!(!session_day_already_rolled_up(&conn, "claude", noon)?);
        conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model)
             VALUES ('2026-06-10', 'claude', 'p1', 'claude-sonnet-4-5')",
            [],
        )?;
        assert!(session_day_already_rolled_up(&conn, "claude", noon)?);
        assert!(!session_day_already_rolled_up(&conn, "codex", noon)?);
        assert!(!session_day_already_rolled_up(
            &conn,
            "claude",
            local_ts(2026, 6, 11, 12, 0, 0)
        )?);

        Ok(())
    }

    #[test]
    fn test_claude_desktop_folds_into_claude_for_display() -> Result<(), AppError> {
        let db = Database::memory()?;
        let ts = local_ts(2026, 6, 10, 12, 0, 0);

        {
            let conn = lock_conn!(db.conn);
            // 一条 Claude Code 行 + 一条 Claude Desktop 网关行，同一时间窗。
            insert_usage_log(
                &conn,
                "cc-1",
                "claude",
                "p-claude",
                "claude-sonnet-4-5",
                "proxy",
                ts,
                100,
                10,
                0,
                0,
                200,
                "0.5",
            )?;
            insert_usage_log(
                &conn,
                "cd-1",
                "claude-desktop",
                "p-desktop",
                "claude-opus-4-8",
                "proxy",
                ts,
                200,
                20,
                0,
                0,
                200,
                "1.5",
            )?;
        }

        // ① 分应用汇总：desktop 折叠进 claude，不再单列 claude-desktop 桶。
        let by_app = db.get_usage_summary_by_app(None, None, None, None)?;
        assert_eq!(by_app.len(), 1, "应只剩一个合并后的 claude 桶");
        assert_eq!(by_app[0].app_type, "claude");
        assert_eq!(by_app[0].summary.total_requests, 2, "两条行都计入 claude");
        assert!(
            !by_app.iter().any(|a| a.app_type == "claude-desktop"),
            "不应再出现 claude-desktop 桶"
        );

        // ② 选中 claude 过滤：汇总应同时覆盖 desktop 行。
        let claude_summary = db.get_usage_summary(None, None, Some("claude"), None, None)?;
        assert_eq!(claude_summary.total_requests, 2);

        // ③ 请求日志按 claude 过滤返回两行，且 desktop 行投影仍是原始 app_type。
        let logs = db.get_request_logs(
            &LogFilters {
                app_type: Some("claude".to_string()),
                ..Default::default()
            },
            0, // 页码从 0 开始
            50,
        )?;
        assert_eq!(logs.total, 2, "claude 过滤含 desktop 行");
        assert!(
            logs.data.iter().any(|r| r.app_type == "claude-desktop"),
            "详情面板需要看到真实入口，行投影不可被折叠"
        );

        // ④ 折叠不外溢：codex 过滤为空。
        let codex_summary = db.get_usage_summary(None, None, Some("codex"), None, None)?;
        assert_eq!(codex_summary.total_requests, 0);

        Ok(())
    }

    #[test]
    fn test_backfill_missing_usage_costs_uses_new_gpt_5_5_pricing() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            insert_usage_log(
                &conn,
                "codex-gpt-5-5-zero-cost",
                "codex",
                "_codex_session",
                "gpt-5.5",
                "codex_session",
                1000,
                1_000_000,
                1_000_000,
                0,
                0,
                200,
                "0",
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        let conn = lock_conn!(db.conn);
        let (input_cost, output_cost, total_cost): (String, String, String) = conn.query_row(
            "SELECT input_cost_usd, output_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'codex-gpt-5-5-zero-cost'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_cost_eq(&input_cost, "5");
        assert_cost_eq(&output_cost, "30");
        assert_cost_eq(&total_cost, "35");

        Ok(())
    }

    #[test]
    fn test_backfill_distinguishes_legacy_and_total_cache_semantics() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            // v12 mirror row: input = fresh + read; creation was reported separately.
            insert_usage_log(
                &conn,
                "legacy-cache-semantics",
                "codex",
                "p1",
                "gpt-5.5",
                "proxy",
                1000,
                800_000,
                0,
                600_000,
                200_000,
                200,
                "0",
            )?;
            // v13 proxy row: input = fresh + read + creation.
            insert_usage_log(
                &conn,
                "total-cache-semantics",
                "codex",
                "p1",
                "gpt-5.5",
                "proxy",
                1001,
                1_000_000,
                0,
                600_000,
                200_000,
                200,
                "0",
            )?;
            conn.execute(
                "UPDATE proxy_request_logs
                 SET input_token_semantics = ?1
                 WHERE request_id = 'total-cache-semantics'",
                [INPUT_TOKEN_SEMANTICS_TOTAL],
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 2);

        let conn = lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT request_id, input_cost_usd
             FROM proxy_request_logs
             WHERE request_id IN ('legacy-cache-semantics', 'total-cache-semantics')
             ORDER BY request_id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, vec!["legacy-cache-semantics", "total-cache-semantics"]);
        for (_, input_cost) in &rows {
            assert_cost_eq(input_cost, "1");
        }

        Ok(())
    }

    #[test]
    fn test_backfill_missing_usage_costs_uses_stored_multiplier() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            insert_usage_log(
                &conn,
                "codex-gpt-5-5-multiplier",
                "codex",
                "_codex_session",
                "gpt-5.5",
                "codex_session",
                1000,
                1_000_000,
                0,
                0,
                0,
                200,
                "0",
            )?;
            conn.execute(
                "UPDATE proxy_request_logs
                 SET cost_multiplier = '1.5'
                 WHERE request_id = 'codex-gpt-5-5-multiplier'",
                [],
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        let conn = lock_conn!(db.conn);
        let (input_cost, total_cost): (String, String) = conn.query_row(
            "SELECT input_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'codex-gpt-5-5-multiplier'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_cost_eq(&input_cost, "5");
        assert_cost_eq(&total_cost, "7.5");

        Ok(())
    }

    #[test]
    fn test_backfill_missing_usage_costs_falls_back_to_request_model() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (
                    'codex-request-model-fallback', '_codex_session', 'codex', 'unknown', 'gpt-5.5',
                    1000000, 0, 0, 0,
                    '0', '0', '0', '0',
                    '0', 100, 200, 1000, 'codex_session'
                )",
                [],
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        let conn = lock_conn!(db.conn);
        let total_cost: String = conn.query_row(
            "SELECT total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'codex-request-model-fallback'",
            [],
            |row| row.get(0),
        )?;
        assert_cost_eq(&total_cost, "5");

        Ok(())
    }

    #[test]
    fn test_backfill_skips_request_model_fallback_for_real_unpriced_model() -> Result<(), AppError>
    {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            // 路由接管场景：model 是上游回显的真实模型（缺定价），request_model
            // 是客户端别名（有定价）。回填不得按别名定价，必须保持 0 成本等待补价。
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (
                    'takeover-unpriced-model', 'provider-1', 'claude',
                    'takeover-real-model-unpriced', 'claude-sonnet-4-6',
                    1000000, 0, 0, 0,
                    '0', '0', '0', '0',
                    '0', 100, 200, 1000, 'proxy'
                )",
                [],
            )?;
        }

        // request_model（claude-sonnet-4-6）有定价，但 model 是真实模型名：不得回退
        assert_eq!(db.backfill_missing_usage_costs()?, 0);

        {
            let conn = lock_conn!(db.conn);
            let total_cost: String = conn.query_row(
                "SELECT total_cost_usd
                 FROM proxy_request_logs WHERE request_id = 'takeover-unpriced-model'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(total_cost, "0");

            // 补上真实模型定价后，回填必须按真实模型价格修复（0 成本行未被污染固化）
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('takeover-real-model-unpriced', 'Takeover Real Model', '0.6', '2.5')",
                [],
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        let conn = lock_conn!(db.conn);
        let total_cost: String = conn.query_row(
            "SELECT total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'takeover-unpriced-model'",
            [],
            |row| row.get(0),
        )?;
        assert_cost_eq(&total_cost, "0.6");

        Ok(())
    }

    #[test]
    fn test_backfill_uses_persisted_pricing_model() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            // request 计价模式 + 接管：写入时锚定出站模型 kimi-k2-novel（当时缺价），
            // 但上游回显了别名 → model/request_model 都是 claude-sonnet-4-6（有定价）。
            // 回填必须按落库的 pricing_model 重算，不得换用 model 列的别名价格。
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, pricing_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (
                    'persisted-pricing-model', 'provider-1', 'claude',
                    'claude-sonnet-4-6', 'claude-sonnet-4-6', 'kimi-k2-novel',
                    1000000, 0, 0, 0,
                    '0', '0', '0', '0',
                    '0', 100, 200, 1000, 'proxy'
                )",
                [],
            )?;
        }

        // pricing_model（kimi-k2-novel）缺价：不得回退到 model 列的别名价格
        assert_eq!(db.backfill_missing_usage_costs()?, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('kimi-k2-novel', 'Kimi K2 Novel', '0.6', '2.5')",
                [],
            )?;
        }

        // 按 pricing_model 也能定位到该行（model/request_model 都不是 kimi-k2-novel）
        assert_eq!(
            db.backfill_missing_usage_costs_for_model("kimi-k2-novel")?,
            1
        );

        let conn = lock_conn!(db.conn);
        let total_cost: String = conn.query_row(
            "SELECT total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'persisted-pricing-model'",
            [],
            |row| row.get(0),
        )?;
        assert_cost_eq(&total_cost, "0.6");

        Ok(())
    }

    #[test]
    fn test_scoped_backfill_matches_raw_alias_rows() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            // 代理日志按上游原文落库：带路由前缀和 :free 后缀的别名形式。
            // 精准回填的筛选必须归一化后匹配，否则这类行要等全量回填才更新。
            insert_usage_log(
                &conn,
                "openrouter-alias-zero-cost",
                "claude",
                "provider-1",
                "openrouter/moonshot/kimi-k2-novel:free",
                "proxy",
                1000,
                1_000_000,
                0,
                0,
                0,
                200,
                "0",
            )?;
        }

        // 定价缺失时不应回填
        assert_eq!(db.backfill_missing_usage_costs()?, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('kimi-k2-novel', 'Kimi K2 Novel', '0.6', '2.5')",
                [],
            )?;
        }

        // 按归一化 ID 精准回填，应命中以原始别名落库的行
        assert_eq!(
            db.backfill_missing_usage_costs_for_model("kimi-k2-novel")?,
            1
        );

        let conn = lock_conn!(db.conn);
        let total_cost: String = conn.query_row(
            "SELECT total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'openrouter-alias-zero-cost'",
            [],
            |row| row.get(0),
        )?;
        assert_cost_eq(&total_cost, "0.6");

        Ok(())
    }

    #[test]
    fn test_backfill_missing_usage_costs_keeps_claude_fresh_input() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            insert_usage_log(
                &conn,
                "claude-cache-fresh-input",
                "claude",
                "_session",
                "claude-haiku-4-5",
                "session_log",
                1000,
                100,
                0,
                200,
                0,
                200,
                "0",
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        let conn = lock_conn!(db.conn);
        let (input_cost, cache_read_cost, total_cost): (String, String, String) = conn.query_row(
            "SELECT input_cost_usd, cache_read_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'claude-cache-fresh-input'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_cost_eq(&input_cost, "0.0001");
        assert_cost_eq(&cache_read_cost, "0.00002");
        assert_cost_eq(&total_cost, "0.00012");

        Ok(())
    }

    #[test]
    fn test_backfill_grokbuild_total_semantics_subtracts_cache() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (
                    model_id, display_name, input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
                ) VALUES ('grok-backfill-test', 'Grok Backfill Test', '2', '10', '0.5', '2.5')",
                [],
            )?;
            // Grok Build 与 Codex 同为 OpenAI Responses 语义：input 已包含 cache read + write。
            insert_usage_log(
                &conn,
                "grokbuild-total-semantics",
                "grokbuild",
                "p1",
                "grok-backfill-test",
                "proxy",
                1000,
                1000,
                0,
                300,
                200,
                200,
                "0",
            )?;
            conn.execute(
                "UPDATE proxy_request_logs
                 SET input_token_semantics = ?1
                 WHERE request_id = 'grokbuild-total-semantics'",
                [INPUT_TOKEN_SEMANTICS_TOTAL],
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        let conn = lock_conn!(db.conn);
        let (input_cost, cache_read_cost, cache_creation_cost, total_cost): (
            String,
            String,
            String,
            String,
        ) = conn.query_row(
            "SELECT input_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'grokbuild-total-semantics'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        // 500 fresh input tokens × $2/M, not 1000.
        assert_cost_eq(&input_cost, "0.001");
        assert_cost_eq(&cache_read_cost, "0.00015");
        assert_cost_eq(&cache_creation_cost, "0.0005");
        assert_cost_eq(&total_cost, "0.00165");

        Ok(())
    }

    #[test]
    fn test_backfill_tiny_cost_not_rounded_to_zero() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('tiny-price-model', 'Tiny Price Model', '0.25', '0')",
                [],
            )?;
            insert_usage_log(
                &conn,
                "tiny-cost-row",
                "claude",
                "p1",
                "tiny-price-model",
                "proxy",
                1000,
                1,
                0,
                0,
                0,
                200,
                "0",
            )?;
        }

        assert_eq!(db.backfill_missing_usage_costs()?, 1);

        {
            let conn = lock_conn!(db.conn);
            let total_cost: String = conn.query_row(
                "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'tiny-cost-row'",
                [],
                |row| row.get(0),
            )?;
            assert_cost_eq(&total_cost, "0.00000025");
        }

        // 已有非零成本的行不再是回填候选，不会被反复 UPDATE。
        assert_eq!(db.backfill_missing_usage_costs()?, 0);

        Ok(())
    }

    /// SQLite `total_changes()`：该连接累计写入的行数（rusqlite 0.31 未封装）。
    fn total_changes(conn: &Connection) -> i64 {
        conn.query_row("SELECT total_changes()", [], |row| row.get(0))
            .expect("read total_changes")
    }

    fn reset_pricing_cache_misses() {
        PRICING_CACHE_MISSES.with(|misses| misses.set(0));
    }

    fn pricing_cache_misses() -> usize {
        PRICING_CACHE_MISSES.with(|misses| misses.get())
    }

    fn insert_zero_cost_rows(
        conn: &Connection,
        prefix: &str,
        model: &str,
        count: usize,
    ) -> Result<(), AppError> {
        for i in 0..count {
            insert_usage_log(
                conn,
                &format!("{prefix}-{i}"),
                "codex",
                "p1",
                model,
                "proxy",
                1000 + i as i64,
                1_000_000,
                0,
                0,
                0,
                200,
                "0",
            )?;
        }
        Ok(())
    }

    #[test]
    fn backfill_caches_pricing_misses() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        conn.execute_batch("BEGIN")?;
        insert_zero_cost_rows(&conn, "unpriced", "custom-unpriced-model", 5_000)?;
        conn.execute_batch("COMMIT")?;

        reset_pricing_cache_misses();
        let changes_before = total_changes(&conn);
        assert_eq!(
            Database::backfill_missing_usage_costs_on_conn(&conn, None)?,
            0
        );
        assert_eq!(total_changes(&conn), changes_before);
        assert_eq!(
            pricing_cache_misses(),
            1,
            "an unpriced key is resolved once per backfill, not once per row"
        );

        Ok(())
    }

    #[test]
    fn backfill_returns_early_when_no_key_resolves() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        insert_zero_cost_rows(&conn, "unpriced", "custom-unpriced-model", 3)?;
        // 这一行无法映射成 RequestLogDetail：只要回填加载了候选行就会报错，
        // 因此 Ok(0) 证明没有任何键可解析时根本没有加载行。
        conn.execute(
            "UPDATE proxy_request_logs SET latency_ms = 'unreadable' WHERE request_id = 'unpriced-0'",
            [],
        )?;

        let changes_before = total_changes(&conn);
        assert_eq!(
            Database::backfill_missing_usage_costs_on_conn(&conn, None)?,
            0
        );
        assert_eq!(
            Database::backfill_missing_usage_costs_on_conn(&conn, Some("gpt-5.5"))?,
            0
        );
        assert_eq!(total_changes(&conn), changes_before);

        Ok(())
    }

    #[test]
    fn backfill_does_not_rewrite_zero_total_rows() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('free-model', 'Free Model', '0', '0')",
                [],
            )?;
            insert_zero_cost_rows(&conn, "free", "free-model", 1)?;
            insert_zero_cost_rows(&conn, "zero-multiplier", "gpt-5.5", 1)?;
            conn.execute(
                "UPDATE proxy_request_logs SET cost_multiplier = '0'
                 WHERE request_id = 'zero-multiplier-0'",
                [],
            )?;
        }

        for _ in 0..2 {
            let conn = lock_conn!(db.conn);
            let changes_before = total_changes(&conn);
            assert_eq!(
                Database::backfill_missing_usage_costs_on_conn(&conn, None)?,
                0
            );
            assert_eq!(total_changes(&conn), changes_before);
        }

        let logs = db.get_request_logs(&LogFilters::default(), 0, 10)?;
        let free = logs
            .data
            .iter()
            .find(|log| log.request_id == "free-0")
            .expect("free-model row listed");
        assert_cost_eq(&free.total_cost_usd, "0");
        let zero_multiplier = logs
            .data
            .iter()
            .find(|log| log.request_id == "zero-multiplier-0")
            .expect("zero-multiplier row listed");
        assert_cost_eq(&zero_multiplier.input_cost_usd, "5");
        assert_cost_eq(&zero_multiplier.total_cost_usd, "0");

        Ok(())
    }

    #[test]
    fn backfill_does_not_load_rows_of_free_models() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('free-model', 'Free Model', '0', '0')",
            [],
        )?;
        insert_zero_cost_rows(&conn, "free", "free-model", 3)?;
        // 与 backfill_returns_early_when_no_key_resolves 相同：加载候选行就会报错，
        // Ok(0) 说明只解析到免费定价时没有加载任何行。
        conn.execute(
            "UPDATE proxy_request_logs SET latency_ms = 'unreadable' WHERE request_id = 'free-0'",
            [],
        )?;

        let changes_before = total_changes(&conn);
        assert_eq!(
            Database::backfill_missing_usage_costs_on_conn(&conn, None)?,
            0
        );
        assert_eq!(
            Database::backfill_missing_usage_costs_on_conn(&conn, Some("free-model"))?,
            0
        );
        assert_eq!(total_changes(&conn), changes_before);

        Ok(())
    }

    #[test]
    fn backfill_updates_only_resolvable_keys() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        insert_zero_cost_rows(&conn, "priced", "gpt-5.5", 3)?;
        insert_zero_cost_rows(&conn, "unpriced", "custom-unpriced-model", 3)?;
        insert_zero_cost_rows(&conn, "placeholder", "unknown", 2)?;
        conn.execute(
            "UPDATE proxy_request_logs SET request_model = 'gpt-5.5'
             WHERE request_id LIKE 'placeholder-%'",
            [],
        )?;

        reset_pricing_cache_misses();
        assert_eq!(
            Database::backfill_missing_usage_costs_on_conn(&conn, None)?,
            5
        );
        // gpt-5.5、custom-unpriced-model、unknown 各查一次；行循环全部命中缓存
        assert_eq!(pricing_cache_misses(), 3);

        let mut stmt = conn.prepare(
            "SELECT request_id, input_cost_usd, total_cost_usd
             FROM proxy_request_logs ORDER BY request_id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(rows.len(), 8);
        for (request_id, input_cost, total_cost) in &rows {
            if request_id.starts_with("unpriced-") {
                assert_eq!(input_cost, "0", "{request_id}");
                assert_eq!(total_cost, "0", "{request_id}");
            } else {
                assert_cost_eq(input_cost, "5");
                assert_cost_eq(total_cost, "5");
            }
        }

        Ok(())
    }

    #[test]
    fn resolve_log_pricing_matches_existing_rules() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('custom-priced-model', 'Custom', '0.6', '2.5')",
            [],
        )?;

        let gpt_5_5 = Some(rust_decimal::Decimal::from(5));
        let custom = Some(rust_decimal::Decimal::from_str("0.6").unwrap());
        // (pricing_model, model, request_model, expected input price)
        let cases = [
            // 落库的 pricing_model 优先：有价按它算，缺价不回退到 model/request_model
            (Some("gpt-5.5"), "custom-priced-model", None, gpt_5_5),
            (Some("kimi-k2-novel"), "gpt-5.5", Some("gpt-5.5"), None),
            // 占位 pricing_model 视同缺失，按历史行规则走 model
            (Some(""), "gpt-5.5", None, gpt_5_5),
            (Some("unknown"), "custom-priced-model", None, custom),
            (None, "gpt-5.5", Some("custom-priced-model"), gpt_5_5),
            // model 是真实模型名但缺价：不得回退到 request_model 别名
            (None, "takeover-real-model", Some("gpt-5.5"), None),
            // model 是占位符：回退到 request_model
            (None, "unknown", Some("gpt-5.5"), gpt_5_5),
            (Some("null"), "", Some("custom-priced-model"), custom),
            (None, "unknown", None, None),
            (None, "unknown", Some("unknown"), None),
        ];

        let mut cache = PricingCache::new();
        for (pricing_model, model, request_model, expected) in cases {
            let resolved = Database::resolve_log_pricing(
                &conn,
                &mut cache,
                pricing_model,
                model,
                request_model,
            )?
            .map(|pricing| pricing.input);
            assert_eq!(
                resolved, expected,
                "pricing_model={pricing_model:?} model={model:?} request_model={request_model:?}"
            );
        }

        Ok(())
    }

    #[test]
    fn test_get_usage_summary() -> Result<(), AppError> {
        let db = Database::memory()?;

        // 插入测试数据
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params!["req1", "p1", "claude", "claude-3", 100, 50, "0.01", 100, 200, 1000],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params!["req2", "p1", "claude", "claude-3", 200, 100, "0.02", 150, 200, 2000],
            )?;
        }

        let summary = db.get_usage_summary(None, None, None, None, None)?;
        assert_eq!(summary.total_requests, 2);
        assert_eq!(summary.success_rate, 100.0);

        Ok(())
    }

    #[test]
    fn test_get_usage_summary_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
        let db = Database::memory()?;
        let start = local_ts(2024, 1, 1, 12, 0, 0);
        let end = local_ts(2024, 1, 3, 12, 0, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-01-01",
                    "claude",
                    "p1",
                    "claude-3",
                    10,
                    10,
                    1000,
                    500,
                    0,
                    0,
                    "1.00",
                    100
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-01-02",
                    "claude",
                    "p1",
                    "claude-3",
                    20,
                    19,
                    2000,
                    1000,
                    0,
                    0,
                    "2.00",
                    120
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-01-03",
                    "claude",
                    "p1",
                    "claude-3",
                    30,
                    29,
                    3000,
                    1500,
                    0,
                    0,
                    "3.00",
                    140
                ],
            )?;
        }

        let summary = db.get_usage_summary(Some(start), Some(end), Some("claude"), None, None)?;
        assert_eq!(summary.total_requests, 20);
        assert_eq!(summary.total_input_tokens, 2000);
        assert_eq!(summary.total_output_tokens, 1000);

        Ok(())
    }

    #[test]
    fn test_provider_and_model_filters_cover_detail_and_rollup() -> Result<(), AppError> {
        let db = Database::memory()?;
        let detail_ts = local_ts(2026, 6, 10, 12, 0, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES
                 ('prov-a', 'claude', 'Packy', '{}'),
                 ('prov-b', 'claude', 'DeepSeek', '{}')",
                [],
            )?;

            insert_usage_log(
                &conn,
                "a-1",
                "claude",
                "prov-a",
                "claude-sonnet-4-6",
                "proxy",
                detail_ts,
                100,
                10,
                0,
                0,
                200,
                "1.0",
            )?;
            insert_usage_log(
                &conn,
                "b-1",
                "claude",
                "prov-b",
                "deepseek-v3",
                "proxy",
                detail_ts,
                200,
                20,
                0,
                0,
                200,
                "2.0",
            )?;
            // 会话占位行：providers 表无此 id，展示名走 CASE 映射。
            insert_usage_log(
                &conn,
                "s-1",
                "claude",
                "_session",
                "claude-sonnet-4-6",
                "session_log",
                detail_ts,
                999,
                99,
                0,
                0,
                200,
                "0.5",
            )?;
            // 计价模型与请求模型不同的行：模型筛选必须按有效计价模型命中。
            insert_usage_log(
                &conn,
                "a-2",
                "claude",
                "prov-a",
                "alias-model",
                "proxy",
                detail_ts,
                50,
                5,
                0,
                0,
                200,
                "0.3",
            )?;
            conn.execute(
                "UPDATE proxy_request_logs SET pricing_model = 'real-model' WHERE request_id = 'a-2'",
                [],
            )?;

            // rollup 历史日行：无范围过滤时全部计入。
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES
                ('2026-06-08', 'claude', 'prov-a', 'claude-sonnet-4-6', 5, 5, 500, 50, 0, 0, '5.0', 100),
                ('2026-06-08', 'claude', 'prov-b', 'deepseek-v3', 7, 7, 700, 70, 0, 0, '7.0', 100)",
                [],
            )?;
        }

        // ① 汇总按 Provider 展示名过滤：明细 + rollup 都命中。
        let packy = db.get_usage_summary(None, None, None, Some("Packy"), None)?;
        assert_eq!(packy.total_requests, 7, "a-1 + a-2 + rollup 5");

        // ② 汇总按模型过滤（有效计价模型口径）。
        let deepseek = db.get_usage_summary(None, None, None, None, Some("deepseek-v3"))?;
        assert_eq!(deepseek.total_requests, 8, "b-1 + rollup 7");

        // ③ pricing_model 优先于 model：alias-model 查不到，real-model 查得到。
        let by_alias = db.get_usage_summary(None, None, None, None, Some("alias-model"))?;
        assert_eq!(by_alias.total_requests, 0);
        let by_real = db.get_usage_summary(None, None, None, None, Some("real-model"))?;
        assert_eq!(by_real.total_requests, 1);

        // ④ 会话占位行可按可读名选中。
        let session = db.get_usage_summary(None, None, None, Some("Claude (Session)"), None)?;
        assert_eq!(session.total_requests, 1);

        // ⑤ Provider 统计 + 模型过滤：只剩 DeepSeek 一行。
        let provider_stats = db.get_provider_stats(None, None, None, None, Some("deepseek-v3"))?;
        assert_eq!(provider_stats.len(), 1);
        assert_eq!(provider_stats[0].provider_name, "DeepSeek");
        assert_eq!(provider_stats[0].request_count, 8);

        // ⑥ 模型统计 + Provider 过滤：只剩 Packy 名下的模型。
        let model_stats = db.get_model_stats(None, None, None, Some("Packy"), None)?;
        let models: Vec<&str> = model_stats.iter().map(|m| m.model.as_str()).collect();
        assert!(models.contains(&"claude-sonnet-4-6"));
        assert!(models.contains(&"real-model"));
        assert!(!models.contains(&"deepseek-v3"));

        // ⑦ 分应用汇总（Hero 卡片数据源）同样受过滤影响。
        let by_app = db.get_usage_summary_by_app(None, None, Some("Packy"), None)?;
        assert_eq!(by_app.len(), 1);
        assert_eq!(by_app[0].app_type, "claude");
        assert_eq!(by_app[0].summary.total_requests, 7);

        // ⑧ 趋势（>24h 走天分桶 + rollup 分支）。
        let t_start = local_ts(2026, 6, 8, 0, 0, 0);
        let t_end = local_ts(2026, 6, 10, 23, 59, 0);
        let trends = db.get_daily_trends(Some(t_start), Some(t_end), None, Some("Packy"), None)?;
        let total_req: u64 = trends.iter().map(|d| d.request_count).sum();
        assert_eq!(total_req, 7, "明细 2 + rollup 5");

        // ⑨ 趋势 ≤24h 走小时分桶分支（?1/?2/?3 编号参数与追加过滤混用的路径），
        //    同时验证 Provider + 模型组合过滤。
        let h_start = local_ts(2026, 6, 10, 0, 0, 0);
        let h_end = local_ts(2026, 6, 10, 20, 0, 0);
        let hourly = db.get_daily_trends(
            Some(h_start),
            Some(h_end),
            None,
            Some("Packy"),
            Some("claude-sonnet-4-6"),
        )?;
        let hourly_req: u64 = hourly.iter().map(|d| d.request_count).sum();
        assert_eq!(hourly_req, 1, "仅 a-1 命中（a-2 计价模型不同）");

        // ⑩ 请求日志列表与下拉同口径：精确名 + 有效计价模型。
        let logs = db.get_request_logs(
            &LogFilters {
                provider_name: Some("Packy".to_string()),
                model: Some("real-model".to_string()),
                ..Default::default()
            },
            0,
            10,
        )?;
        assert_eq!(logs.total, 1);
        assert_eq!(logs.data[0].request_id, "a-2");

        Ok(())
    }

    #[test]
    fn test_get_usage_summary_includes_end_day_rollup_for_minute_precision_end_time(
    ) -> Result<(), AppError> {
        let db = Database::memory()?;
        let start = local_ts(2024, 1, 1, 0, 0, 0);
        let end = local_ts(2024, 1, 2, 23, 59, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-01-01",
                    "claude",
                    "p1",
                    "claude-3",
                    10,
                    10,
                    1000,
                    500,
                    0,
                    0,
                    "1.00",
                    100
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-01-02",
                    "claude",
                    "p1",
                    "claude-3",
                    20,
                    19,
                    2000,
                    1000,
                    0,
                    0,
                    "2.00",
                    120
                ],
            )?;
        }

        let summary = db.get_usage_summary(Some(start), Some(end), Some("claude"), None, None)?;
        assert_eq!(summary.total_requests, 30);
        assert_eq!(summary.total_input_tokens, 3000);
        assert_eq!(summary.total_output_tokens, 1500);

        Ok(())
    }

    #[test]
    fn test_effective_usage_dedup_prefers_proxy_for_session_sources() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            insert_usage_log(
                &conn,
                "codex-proxy",
                "codex",
                "openai",
                "GPT-5.4",
                "proxy",
                10_000,
                100,
                20,
                10,
                7,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "codex-session-dup",
                "codex",
                "_codex_session",
                "gpt-5.4",
                "codex_session",
                10_060,
                100,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "claude-proxy",
                "claude",
                "openai-compatible",
                "claude-sonnet-4-5",
                "proxy",
                25_000,
                300,
                60,
                20,
                5,
                200,
                "0.30",
            )?;
            insert_usage_log(
                &conn,
                "claude-session-dup",
                "claude",
                "_session",
                "claude-sonnet-4-5",
                "session_log",
                25_060,
                300,
                60,
                20,
                5,
                200,
                "0.30",
            )?;
            insert_usage_log(
                &conn,
                "gemini-proxy",
                "gemini",
                "google",
                "gemini-2.5-pro",
                "proxy",
                20_000,
                200,
                40,
                30,
                0,
                200,
                "0.20",
            )?;
            insert_usage_log(
                &conn,
                "gemini-session-dup",
                "gemini",
                "_gemini_session",
                "gemini-2.5-pro",
                "gemini_session",
                20_060,
                200,
                40,
                30,
                0,
                200,
                "0.20",
            )?;
            insert_usage_log(
                &conn,
                "codex-session-only",
                "codex",
                "_codex_session",
                "gpt-5.4",
                "codex_session",
                30_000,
                50,
                5,
                0,
                0,
                200,
                "0.02",
            )?;
        }

        let summary = db.get_usage_summary(None, None, None, None, None)?;
        assert_eq!(summary.total_requests, 4);
        // codex-proxy contributes 100-10=90; gemini-proxy contributes 200-30=170
        // (both cache-inclusive providers). claude-proxy=300, codex-session-only=50.
        // 90 + 170 + 300 + 50 = 610.
        assert_eq!(summary.total_input_tokens, 610);
        assert_eq!(summary.total_output_tokens, 125);
        assert_eq!(summary.total_cache_read_tokens, 60);
        assert_eq!(summary.total_cache_creation_tokens, 12);
        // real_total = fresh_input(610) + output(125) + cache_create(12) + cache_read(60) = 807
        assert_eq!(summary.real_total_tokens, 807);
        // hit_rate = 60 / (610 + 12 + 60) = 60 / 682
        let expected_hit_rate = 60.0_f64 / 682.0_f64;
        assert!((summary.cache_hit_rate - expected_hit_rate).abs() < 1e-9);

        let trends = db.get_daily_trends(Some(0), Some(40_000), None, None, None)?;
        assert_eq!(trends.iter().map(|stat| stat.request_count).sum::<u64>(), 4);

        let provider_stats = db.get_provider_stats(None, None, None, None, None)?;
        assert_eq!(
            provider_stats
                .iter()
                .map(|stat| stat.request_count)
                .sum::<u64>(),
            4
        );
        assert!(provider_stats
            .iter()
            .any(|stat| stat.provider_id == "_codex_session" && stat.request_count == 1));
        assert!(!provider_stats
            .iter()
            .any(|stat| stat.provider_id == "_gemini_session"));
        assert!(!provider_stats
            .iter()
            .any(|stat| stat.provider_id == "_session"));

        let model_stats = db.get_model_stats(None, None, None, None, None)?;
        assert_eq!(
            model_stats
                .iter()
                .map(|stat| stat.request_count)
                .sum::<u64>(),
            4
        );

        let logs = db.get_request_logs(&LogFilters::default(), 0, 10)?;
        let request_ids: Vec<&str> = logs
            .data
            .iter()
            .map(|log| log.request_id.as_str())
            .collect();
        assert_eq!(logs.total, 4);
        assert!(request_ids.contains(&"codex-proxy"));
        assert!(request_ids.contains(&"claude-proxy"));
        assert!(request_ids.contains(&"gemini-proxy"));
        assert!(request_ids.contains(&"codex-session-only"));
        assert!(!request_ids.contains(&"codex-session-dup"));
        assert!(!request_ids.contains(&"claude-session-dup"));
        assert!(!request_ids.contains(&"gemini-session-dup"));

        let breakdown = crate::services::session_usage::get_data_source_breakdown(&db)?;
        let proxy_count = breakdown
            .iter()
            .find(|item| item.data_source == "proxy")
            .map(|item| item.request_count);
        let codex_session_count = breakdown
            .iter()
            .find(|item| item.data_source == "codex_session")
            .map(|item| item.request_count);
        let gemini_session_count = breakdown
            .iter()
            .find(|item| item.data_source == "gemini_session")
            .map(|item| item.request_count);
        let session_log_count = breakdown
            .iter()
            .find(|item| item.data_source == "session_log")
            .map(|item| item.request_count);
        assert_eq!(proxy_count, Some(3));
        assert_eq!(codex_session_count, Some(1));
        assert_eq!(gemini_session_count, None);
        assert_eq!(session_log_count, None);

        Ok(())
    }

    #[test]
    fn test_effective_usage_dedup_keeps_non_matching_session_rows() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            insert_usage_log(
                &conn,
                "proxy-base",
                "codex",
                "openai",
                "gpt-5.4",
                "proxy",
                10_000,
                100,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "session-outside-window",
                "codex",
                "_codex_session",
                "gpt-5.4",
                "codex_session",
                10_601,
                100,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "session-token-mismatch",
                "codex",
                "_codex_session",
                "gpt-5.4",
                "codex_session",
                10_060,
                101,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "session-app-mismatch",
                "gemini",
                "_gemini_session",
                "gpt-5.4",
                "gemini_session",
                10_060,
                100,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "session-model-mismatch",
                "codex",
                "_codex_session",
                "different-model",
                "codex_session",
                10_060,
                100,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "proxy-error",
                "codex",
                "openai",
                "gpt-5.4",
                "proxy",
                20_000,
                300,
                60,
                0,
                0,
                500,
                "0.00",
            )?;
            insert_usage_log(
                &conn,
                "session-matches-error-proxy",
                "codex",
                "_codex_session",
                "gpt-5.4",
                "codex_session",
                20_060,
                300,
                60,
                0,
                0,
                200,
                "0.30",
            )?;
            insert_usage_log(
                &conn,
                "claude-proxy-cache-creation",
                "claude",
                "anthropic",
                "claude-sonnet-4-5",
                "proxy",
                30_000,
                100,
                20,
                10,
                5,
                200,
                "0.10",
            )?;
            insert_usage_log(
                &conn,
                "claude-session-cache-creation-mismatch",
                "claude",
                "_session",
                "claude-sonnet-4-5",
                "session_log",
                30_060,
                100,
                20,
                10,
                0,
                200,
                "0.10",
            )?;
        }

        let summary = db.get_usage_summary(None, None, None, None, None)?;
        assert_eq!(summary.total_requests, 9);

        let logs = db.get_request_logs(&LogFilters::default(), 0, 10)?;
        let request_ids: Vec<&str> = logs
            .data
            .iter()
            .map(|log| log.request_id.as_str())
            .collect();
        assert_eq!(logs.total, 9);
        assert!(request_ids.contains(&"session-outside-window"));
        assert!(request_ids.contains(&"session-token-mismatch"));
        assert!(request_ids.contains(&"session-app-mismatch"));
        assert!(request_ids.contains(&"session-model-mismatch"));
        assert!(request_ids.contains(&"session-matches-error-proxy"));
        assert!(request_ids.contains(&"claude-session-cache-creation-mismatch"));

        Ok(())
    }

    #[test]
    fn test_get_model_stats() -> Result<(), AppError> {
        let db = Database::memory()?;

        // 插入测试数据
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "req1",
                    "p1",
                    "claude",
                    "claude-3-sonnet",
                    100,
                    50,
                    "0.01",
                    100,
                    200,
                    1000
                ],
            )?;
        }

        let stats = db.get_model_stats(None, None, None, None, None)?;
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].model, "claude-3-sonnet");
        assert_eq!(stats[0].request_count, 1);

        Ok(())
    }

    #[test]
    fn test_get_provider_stats_with_time_filter() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params!["old", "p1", "claude", "claude-3", 100, 50, "0.01", 100, 200, 1000],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params!["new", "p1", "claude", "claude-3", 200, 75, "0.02", 120, 200, 2000],
            )?;
        }

        let stats = db.get_provider_stats(Some(1500), Some(2500), Some("claude"), None, None)?;
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].provider_id, "p1");
        assert_eq!(stats[0].request_count, 1);
        assert_eq!(stats[0].total_tokens, 275);

        Ok(())
    }

    #[test]
    fn test_get_provider_stats_labels_opencode_session_provider() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            insert_usage_log(
                &conn,
                "opencode-session",
                "opencode",
                "_opencode_session",
                "opencode-model",
                "opencode_session",
                1000,
                100,
                50,
                0,
                0,
                200,
                "0.01",
            )?;
        }

        let stats = db.get_provider_stats(None, None, Some("opencode"), None, None)?;
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].provider_id, "_opencode_session");
        assert_eq!(stats[0].provider_name, "OpenCode (Session)");

        Ok(())
    }

    #[test]
    fn test_get_provider_stats_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
        let db = Database::memory()?;
        let start = local_ts(2024, 2, 1, 12, 0, 0);
        let end = local_ts(2024, 2, 3, 12, 0, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-02-01",
                    "claude",
                    "p-rollup",
                    "claude-3",
                    5,
                    5,
                    500,
                    250,
                    0,
                    0,
                    "0.50",
                    100
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-02-02",
                    "claude",
                    "p-rollup",
                    "claude-3",
                    8,
                    7,
                    800,
                    400,
                    0,
                    0,
                    "0.80",
                    120
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-02-03",
                    "claude",
                    "p-rollup",
                    "claude-3",
                    12,
                    11,
                    1200,
                    600,
                    0,
                    0,
                    "1.20",
                    140
                ],
            )?;
        }

        let stats = db.get_provider_stats(Some(start), Some(end), Some("claude"), None, None)?;
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].provider_id, "p-rollup");
        assert_eq!(stats[0].request_count, 8);
        assert_eq!(stats[0].total_tokens, 1200);

        Ok(())
    }

    fn insert_provider_with_meta(
        conn: &Connection,
        id: &str,
        app_type: &str,
        meta: &str,
    ) -> Result<(), AppError> {
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, ?2, ?1, '{}', ?3)",
            params![id, app_type, meta],
        )?;
        Ok(())
    }

    fn insert_cost_rollup(
        conn: &Connection,
        date: &str,
        app_type: &str,
        provider_id: &str,
        cost: &str,
    ) -> Result<(), AppError> {
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                date, app_type, provider_id, model, request_count, success_count, total_cost_usd
             ) VALUES (?1, ?2, ?3, 'claude-3', 1, 1, ?4)",
            params![date, app_type, provider_id, cost],
        )?;
        Ok(())
    }

    /// 2026-03-15 12:00 local.
    fn spend_now() -> DateTime<Local> {
        Local
            .timestamp_opt(local_ts(2026, 3, 15, 12, 0, 0), 0)
            .single()
            .expect("valid local time")
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_spend_log(
        conn: &Connection,
        request_id: &str,
        app_type: &str,
        provider_id: &str,
        data_source: &str,
        created_at: i64,
        status_code: i64,
        cost: &str,
    ) -> Result<(), AppError> {
        insert_usage_log(
            conn,
            request_id,
            app_type,
            provider_id,
            "claude-3",
            data_source,
            created_at,
            100,
            50,
            0,
            0,
            status_code,
            cost,
        )
    }

    #[test]
    fn provider_spend_overview_splits_today_and_month() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        insert_provider_with_meta(
            &conn,
            "p1",
            "claude",
            r#"{"limitDailyUsd":"5","limitMonthlyUsd":"10"}"#,
        )?;
        insert_provider_with_meta(&conn, "p1", "claude-desktop", "{}")?;
        insert_provider_with_meta(&conn, "p2", "claude", "{}")?;
        insert_provider_with_meta(&conn, "idle", "claude", "{}")?;

        // `month-start` is the first second of the month; `last-month` the second before it.
        #[rustfmt::skip]
        let rows: [(&str, &str, &str, &str, i64, i64, &str); 9] = [
            ("today-early", "claude", "p1", "proxy", local_ts(2026, 3, 15, 0, 30, 0), 200, "2.5"),
            ("today-late", "claude", "p1", "proxy", local_ts(2026, 3, 15, 11, 0, 0), 200, "2.5"),
            ("yesterday", "claude", "p1", "proxy", local_ts(2026, 3, 14, 23, 30, 0), 200, "1.0"),
            ("month-start", "claude", "p1", "proxy", local_ts(2026, 3, 1, 0, 0, 0), 200, "0.25"),
            ("last-month", "claude", "p1", "proxy", local_ts(2026, 2, 28, 23, 59, 59), 200, "100"),
            ("failed-today", "claude", "p2", "proxy", local_ts(2026, 3, 15, 9, 0, 0), 500, "0"),
            ("desktop", "claude-desktop", "p1", "proxy", local_ts(2026, 3, 15, 10, 0, 0), 200, "7"),
            ("session", "claude", "_session", "session_log", local_ts(2026, 3, 15, 10, 0, 0), 200, "3"),
            ("deleted", "claude", "gone", "proxy", local_ts(2026, 3, 15, 10, 0, 0), 200, "8"),
        ];
        for (id, app, provider, source, at, status, cost) in rows {
            insert_spend_log(&conn, id, app, provider, source, at, status, cost)?;
        }
        insert_cost_rollup(&conn, "2026-03-10", "claude", "p1", "4.0")?;
        insert_cost_rollup(&conn, "2026-02-20", "claude", "p1", "50")?;
        // Defensive bound: a rollup never covers today, and one that did must not count.
        insert_cost_rollup(&conn, "2026-03-15", "claude", "p1", "11")?;
        insert_cost_rollup(&conn, "2026-03-05", "claude", "_session", "9")?;
        insert_cost_rollup(&conn, "2026-03-05", "claude-desktop", "p1", "6")?;

        let overview = provider_spend_overview_at(&conn, "claude", spend_now())?;
        assert_eq!(
            overview,
            vec![
                ProviderSpendStatus {
                    provider_id: "p1".to_string(),
                    today_usd: "5.000000".to_string(),
                    month_usd: "10.250000".to_string(),
                    today_requests: 2,
                    last_used_at: Some(local_ts(2026, 3, 15, 11, 0, 0)),
                    daily_limit_usd: Some("5.000000".to_string()),
                    monthly_limit_usd: Some("10.000000".to_string()),
                    daily_exceeded: true,
                    monthly_exceeded: true,
                },
                ProviderSpendStatus {
                    provider_id: "p2".to_string(),
                    today_usd: "0.000000".to_string(),
                    month_usd: "0.000000".to_string(),
                    today_requests: 1,
                    last_used_at: Some(local_ts(2026, 3, 15, 9, 0, 0)),
                    daily_limit_usd: None,
                    monthly_limit_usd: None,
                    daily_exceeded: false,
                    monthly_exceeded: false,
                },
            ]
        );

        let desktop = provider_spend_overview_at(&conn, "claude-desktop", spend_now())?;
        assert_eq!(desktop.len(), 1);
        assert_eq!(desktop[0].provider_id, "p1");
        assert_eq!(desktop[0].today_usd, "7.000000");
        assert_eq!(desktop[0].month_usd, "13.000000");
        assert_eq!(desktop[0].today_requests, 1);
        assert_eq!(desktop[0].daily_limit_usd, None);
        Ok(())
    }

    #[test]
    fn provider_spend_overview_reads_limits_from_meta() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        let providers = [
            ("limit-only", r#"{"limitMonthlyUsd":"20"}"#),
            (
                "blank-and-zero",
                r#"{"limitDailyUsd":"","limitMonthlyUsd":"0"}"#,
            ),
            (
                "text-and-negative",
                r#"{"limitDailyUsd":"abc","limitMonthlyUsd":"-1"}"#,
            ),
            ("broken-meta", "not json"),
            (
                "used",
                r#"{"limitDailyUsd":"abc","limitMonthlyUsd":" 7.5 "}"#,
            ),
        ];
        for (id, meta) in providers {
            insert_provider_with_meta(&conn, id, "codex", meta)?;
        }
        insert_spend_log(
            &conn,
            "used-today",
            "codex",
            "used",
            "proxy",
            local_ts(2026, 3, 15, 10, 0, 0),
            200,
            "1.5",
        )?;

        let overview = provider_spend_overview_at(&conn, "codex", spend_now())?;
        let ids: Vec<&str> = overview.iter().map(|s| s.provider_id.as_str()).collect();
        assert_eq!(ids, ["limit-only", "used"]);

        let limit_only = &overview[0];
        assert_eq!(limit_only.today_usd, "0.000000");
        assert_eq!(limit_only.month_usd, "0.000000");
        assert_eq!(limit_only.today_requests, 0);
        assert_eq!(limit_only.last_used_at, None);
        assert_eq!(limit_only.daily_limit_usd, None);
        assert_eq!(limit_only.monthly_limit_usd.as_deref(), Some("20.000000"));
        assert!(!limit_only.monthly_exceeded);

        let used = &overview[1];
        assert_eq!(used.daily_limit_usd, None);
        assert_eq!(used.monthly_limit_usd.as_deref(), Some("7.500000"));
        assert!(!used.daily_exceeded);
        assert!(!used.monthly_exceeded);
        Ok(())
    }

    #[test]
    fn parse_limit_usd_accepts_only_positive_finite_amounts() {
        use serde_json::json;
        let cases = [
            (json!("5"), Some(5.0)),
            (json!(" 7.5 "), Some(7.5)),
            (json!(3), Some(3.0)),
            (json!(""), None),
            (json!("abc"), None),
            (json!("0"), None),
            (json!("-1"), None),
            (json!("inf"), None),
            (json!("NaN"), None),
            (json!(null), None),
            (json!(true), None),
        ];
        for (value, expected) in cases {
            assert_eq!(parse_limit_usd(Some(&value)), expected, "{value}");
        }
        assert_eq!(parse_limit_usd(None), None);
    }

    /// `(request_id, app_type, model, status_code, error_message)`; rows are one second
    /// apart in this order, so the request log lists them newest (last) first.
    #[rustfmt::skip]
    const STATUS_SEARCH_ROWS: &[(&str, &str, &str, i64, Option<&str>)] = &[
        ("ok-200", "claude", "claude-a_b", 200, None),
        ("ok-204", "claude", "claude-axb", 204, None),
        ("redirect-302", "claude", "claude-3", 302, None),
        ("forbidden-403", "claude", "claude-3", 403, Some("Forbidden")),
        ("missing-404", "claude", "claude-3", 404, None),
        ("rate-429", "claude", "claude-3", 429, Some("rate limit: 50% of quota used")),
        ("server-500", "claude", "claude-3", 500, Some("500 errors in a row")),
        ("gateway-502", "codex", "gpt-5", 502, Some("Bad gateway")),
        ("busy-529", "claude", "claude-3", 529, Some("Upstream is OVERLOADED")),
        ("network-0", "codex", "gpt-5", 0, Some("connection reset")),
        ("codex-ok", "codex", "gpt-5", 200, None),
        ("codex-overloaded", "codex", "gpt-5", 503, Some("overloaded_error")),
    ];

    fn seed_status_search_logs(db: &Database) -> Result<(), AppError> {
        let conn = lock_conn!(db.conn);
        for (idx, (id, app, model, status, error)) in STATUS_SEARCH_ROWS.iter().enumerate() {
            insert_usage_log(
                &conn,
                id,
                app,
                "p1",
                model,
                "proxy",
                1_000 + idx as i64,
                10,
                5,
                0,
                0,
                *status,
                "0.01",
            )?;
            conn.execute(
                "UPDATE proxy_request_logs SET error_message = ?1 WHERE request_id = ?2",
                params![error, id],
            )?;
        }
        conn.execute(
            "UPDATE proxy_request_logs SET request_model = 'alias-requested' \
             WHERE request_id = 'missing-404'",
            [],
        )?;
        Ok(())
    }

    fn request_log_ids(
        db: &Database,
        filters: &LogFilters,
    ) -> Result<(u32, Vec<String>), AppError> {
        let logs = db.get_request_logs(filters, 0, 100)?;
        Ok((
            logs.total,
            logs.data.into_iter().map(|row| row.request_id).collect(),
        ))
    }

    /// Ids of `STATUS_SEARCH_ROWS` that pass `keep`, newest first.
    fn status_search_ids(keep: impl Fn(&str, i64) -> bool) -> Vec<String> {
        STATUS_SEARCH_ROWS
            .iter()
            .rev()
            .filter(|(id, _, _, status, _)| keep(id, *status))
            .map(|(id, ..)| id.to_string())
            .collect()
    }

    #[test]
    fn request_logs_filter_by_status_class() -> Result<(), AppError> {
        let db = Database::memory()?;
        seed_status_search_logs(&db)?;

        let class = |class: &str| LogFilters {
            status_class: Some(class.to_string()),
            ..Default::default()
        };
        type StatusClassCase = (&'static str, fn(i64) -> bool);
        let cases: [StatusClassCase; 4] = [
            ("success", |s| (200..300).contains(&s)),
            ("error", |s| !(200..300).contains(&s)),
            ("client_error", |s| (400..500).contains(&s)),
            ("server_error", |s| s >= 500),
        ];
        for (name, keep) in cases {
            let (total, ids) = request_log_ids(&db, &class(name))?;
            let expected = status_search_ids(|_, status| keep(status));
            assert_eq!(total as usize, expected.len(), "{name}: total");
            assert_eq!(ids, expected, "{name}");
        }
        let (errors, ids) = request_log_ids(&db, &class("error"))?;
        assert_eq!(errors, 9);
        for id in [
            "forbidden-403",
            "missing-404",
            "gateway-502",
            "busy-529",
            "network-0",
        ] {
            assert!(ids.iter().any(|i| i == id), "errors list {id}");
        }

        // Combined with the app filter and paginated.
        let filters = LogFilters {
            app_type: Some("codex".to_string()),
            ..class("error")
        };
        let first = db.get_request_logs(&filters, 0, 2)?;
        let second = db.get_request_logs(&filters, 1, 2)?;
        assert_eq!(first.total, 3);
        assert_eq!(second.total, 3);
        let paged: Vec<&str> = first
            .data
            .iter()
            .chain(&second.data)
            .map(|row| row.request_id.as_str())
            .collect();
        assert_eq!(paged, ["codex-overloaded", "network-0", "gateway-502"]);

        // Without the new fields the request behaves exactly as before.
        assert_eq!(
            request_log_ids(&db, &LogFilters::default())?.0 as usize,
            STATUS_SEARCH_ROWS.len()
        );

        for unknown in ["teapot", "", "Error", "4xx"] {
            let err = db
                .get_request_logs(&class(unknown), 0, 10)
                .expect_err("unknown status class");
            assert!(matches!(err, AppError::InvalidInput(_)), "{unknown}: {err}");
        }
        Ok(())
    }

    #[test]
    fn request_logs_search_matches_ids_models_and_error_text() -> Result<(), AppError> {
        let db = Database::memory()?;
        seed_status_search_logs(&db)?;
        let search = |term: &str| LogFilters {
            search: Some(term.to_string()),
            ..Default::default()
        };
        let ids = |term: &str| -> Result<Vec<String>, AppError> {
            let (total, ids) = request_log_ids(&db, &search(term))?;
            assert_eq!(total as usize, ids.len(), "{term}: total");
            Ok(ids)
        };

        // error_message, case-insensitive, and the request id.
        assert_eq!(ids("overloaded")?, ["codex-overloaded", "busy-529"]);
        // request_id and model.
        assert_eq!(
            ids("GPT-5")?,
            ["codex-overloaded", "codex-ok", "network-0", "gateway-502"]
        );
        // request_model only.
        assert_eq!(ids("alias-req")?, ["missing-404"]);
        // `%` and `_` are literal characters, not wildcards.
        assert_eq!(ids("50%")?, ["rate-429"]);
        assert_eq!(ids("a_b")?, ["ok-200"]);
        // "overloaded_error", but not the "dde" in "Forbidden".
        assert_eq!(ids("d_e")?, ["codex-overloaded"]);
        assert_eq!(ids(r"\")?, Vec::<String>::new());
        // Surrounding whitespace is trimmed; a blank term does not filter.
        assert_eq!(ids("  forbidden ")?, ["forbidden-403"]);
        assert_eq!(ids("   ")?.len(), STATUS_SEARCH_ROWS.len());

        // Combined with a status class and the app filter.
        let filters = LogFilters {
            app_type: Some("codex".to_string()),
            status_class: Some("server_error".to_string()),
            search: Some("overloaded".to_string()),
            ..Default::default()
        };
        assert_eq!(request_log_ids(&db, &filters)?.1, ["codex-overloaded"]);

        let longest = "x".repeat(LOG_SEARCH_MAX_CHARS);
        assert_eq!(ids(&longest)?, Vec::<String>::new());
        let too_long = format!("{longest}y");
        assert!(matches!(
            db.get_request_logs(&search(&too_long), 0, 10),
            Err(AppError::InvalidInput(_))
        ));
        Ok(())
    }

    #[test]
    fn reaches_limit_compares_at_display_precision() {
        assert!(reaches_limit(5.0, Some(5.0)));
        assert!(reaches_limit(0.1 + 0.7, Some(0.8)));
        assert!(!reaches_limit(0.799_999, Some(0.8)));
        assert!(!reaches_limit(100.0, None));
    }

    #[test]
    fn test_get_daily_trends_respects_shorter_than_24_hours() -> Result<(), AppError> {
        let db = Database::memory()?;

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "req-short",
                    "p1",
                    "claude",
                    "claude-3",
                    100,
                    50,
                    "0.01",
                    100,
                    200,
                    10_800
                ],
            )?;
        }

        let stats = db.get_daily_trends(Some(0), Some(15 * 60 * 60), Some("claude"), None, None)?;
        assert_eq!(stats.len(), 15);
        assert_eq!(stats[3].request_count, 1);

        Ok(())
    }

    #[test]
    fn test_get_daily_trends_groups_ranges_longer_than_24_hours_by_local_day(
    ) -> Result<(), AppError> {
        let db = Database::memory()?;
        let start = local_ts(2024, 3, 1, 12, 0, 0);
        let end = local_ts(2024, 3, 3, 12, 0, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "day-1-detail",
                    "p1",
                    "claude",
                    "claude-3",
                    100,
                    50,
                    "0.01",
                    100,
                    200,
                    local_ts(2024, 3, 1, 13, 0, 0)
                ],
            )?;
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "day-3-detail",
                    "p1",
                    "claude",
                    "claude-3",
                    200,
                    75,
                    "0.02",
                    110,
                    200,
                    local_ts(2024, 3, 3, 10, 0, 0)
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-03-02",
                    "claude",
                    "p1",
                    "claude-3",
                    4,
                    4,
                    400,
                    200,
                    0,
                    0,
                    "0.40",
                    120
                ],
            )?;
        }

        let stats = db.get_daily_trends(Some(start), Some(end), Some("claude"), None, None)?;
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[0].request_count, 1);
        assert_eq!(stats[0].total_tokens, 150);
        assert_eq!(stats[1].request_count, 4);
        assert_eq!(stats[1].total_tokens, 600);
        assert_eq!(stats[2].request_count, 1);
        assert_eq!(stats[2].total_tokens, 275);

        Ok(())
    }

    #[test]
    fn test_hourly_trend_merges_end_boundary_row() -> Result<(), AppError> {
        let db = Database::memory()?;
        let end = local_ts(2024, 5, 10, 15, 0, 0);
        let start = end - 24 * 60 * 60;

        {
            let conn = lock_conn!(db.conn);
            for i in 0..3 {
                insert_usage_log(
                    &conn,
                    &format!("last-hour-{i}"),
                    "claude",
                    "p1",
                    "claude-3",
                    "proxy",
                    end - 1800,
                    100,
                    50,
                    10,
                    5,
                    200,
                    "0.010000",
                )?;
            }
            insert_usage_log(
                &conn,
                "end-boundary",
                "claude",
                "p1",
                "claude-3",
                "proxy",
                end,
                200,
                70,
                20,
                0,
                200,
                "0.020000",
            )?;
        }

        let stats = db.get_daily_trends(Some(start), Some(end), None, None, None)?;
        assert_eq!(stats.len(), 24);
        let last = &stats[23];
        assert_eq!(last.request_count, 4);
        assert_eq!(last.total_cost, "0.050000");
        assert_eq!(last.total_input_tokens, 3 * 100 + 200);
        assert_eq!(last.total_output_tokens, 3 * 50 + 70);
        assert_eq!(last.total_tokens, 3 * 150 + 270);
        assert_eq!(last.total_cache_read_tokens, 3 * 10 + 20);
        assert_eq!(last.total_cache_creation_tokens, 3 * 5);
        assert!(stats[..23].iter().all(|s| s.request_count == 0));

        Ok(())
    }

    #[test]
    fn test_hourly_trend_totals_match_summary() -> Result<(), AppError> {
        let db = Database::memory()?;
        let end = local_ts(2024, 6, 2, 9, 0, 0);
        let start = end - 24 * 60 * 60;

        {
            let conn = lock_conn!(db.conn);
            let mut offsets: Vec<i64> = (0..40).map(|i| (i * 7_919 + 613) % 86_400).collect();
            offsets.push(0);
            offsets.push(86_400);
            for (i, offset) in offsets.into_iter().enumerate() {
                let i = i as i64;
                let (app_type, model) = if i % 3 == 0 {
                    ("codex", "gpt-5.5")
                } else {
                    ("claude", "claude-3")
                };
                insert_usage_log(
                    &conn,
                    &format!("spread-{i}"),
                    app_type,
                    "p1",
                    model,
                    "proxy",
                    start + offset,
                    1_000 + i * 13,
                    200 + i * 7,
                    if app_type == "codex" { 300 } else { i * 3 },
                    i % 4,
                    200,
                    &format!("{:.6}", 0.001_234 * (i + 1) as f64),
                )?;
            }
        }

        for app_type in [None, Some("claude"), Some("codex")] {
            let stats = db.get_daily_trends(Some(start), Some(end), app_type, None, None)?;
            let summary = db.get_usage_summary(Some(start), Some(end), app_type, None, None)?;
            assert_eq!(stats.len(), 24);

            let requests: u64 = stats.iter().map(|s| s.request_count).sum();
            let cost: f64 = stats
                .iter()
                .map(|s| s.total_cost.parse::<f64>().unwrap())
                .sum();
            let input: u64 = stats.iter().map(|s| s.total_input_tokens).sum();
            let output: u64 = stats.iter().map(|s| s.total_output_tokens).sum();
            let cache_read: u64 = stats.iter().map(|s| s.total_cache_read_tokens).sum();
            let cache_creation: u64 = stats.iter().map(|s| s.total_cache_creation_tokens).sum();

            assert_eq!(requests, summary.total_requests, "app_type={app_type:?}");
            let summary_cost: f64 = summary.total_cost.parse().unwrap();
            assert!(
                (cost - summary_cost).abs() < 1e-9,
                "app_type={app_type:?}: trend cost {cost} != summary cost {summary_cost}"
            );
            assert_eq!(input, summary.total_input_tokens, "app_type={app_type:?}");
            assert_eq!(output, summary.total_output_tokens, "app_type={app_type:?}");
            assert_eq!(cache_read, summary.total_cache_read_tokens);
            assert_eq!(cache_creation, summary.total_cache_creation_tokens);
        }

        Ok(())
    }

    #[test]
    fn test_get_model_stats_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
        let db = Database::memory()?;
        let start = local_ts(2024, 4, 1, 12, 0, 0);
        let end = local_ts(2024, 4, 3, 12, 0, 0);

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-04-01",
                    "claude",
                    "p1",
                    "claude-3-haiku",
                    6,
                    6,
                    600,
                    300,
                    0,
                    0,
                    "0.60",
                    100
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-04-02",
                    "claude",
                    "p1",
                    "claude-3-haiku",
                    9,
                    8,
                    900,
                    450,
                    0,
                    0,
                    "0.90",
                    110
                ],
            )?;
            conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    "2024-04-03",
                    "claude",
                    "p1",
                    "claude-3-haiku",
                    12,
                    11,
                    1200,
                    600,
                    0,
                    0,
                    "1.20",
                    130
                ],
            )?;
        }

        let stats = db.get_model_stats(Some(start), Some(end), Some("claude"), None, None)?;
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].model, "claude-3-haiku");
        assert_eq!(stats[0].request_count, 9);
        assert_eq!(stats[0].total_tokens, 1350);

        Ok(())
    }

    #[test]
    fn test_strip_model_date_suffix_is_utf8_safe() {
        assert_eq!(
            strip_model_date_suffix("模型-2026-05-14").as_deref(),
            Some("模型")
        );
        assert_eq!(strip_model_date_suffix("abc🚀12345678"), None);
    }

    #[test]
    fn test_strip_model_date_suffix_handles_six_digit_yymmdd() {
        // 火山方舟 6 位 YYMMDD 后缀应被剥离（doubao 全系都用这种格式）。
        assert_eq!(
            strip_model_date_suffix("doubao-seed-2-1-pro-260628").as_deref(),
            Some("doubao-seed-2-1-pro")
        );
        assert_eq!(
            strip_model_date_suffix("doubao-seed-1-6-250615").as_deref(),
            Some("doubao-seed-1-6")
        );
        // 8 位 YYYYMMDD 仍照旧剥离。
        assert_eq!(
            strip_model_date_suffix("claude-3-5-sonnet-20241022").as_deref(),
            Some("claude-3-5-sonnet")
        );
        // 月/日非法的 6 位尾巴（版本号等）不剥离，避免误伤。
        assert_eq!(strip_model_date_suffix("foo-bar-123456"), None); // 月=34
        assert_eq!(strip_model_date_suffix("widget-209900"), None); // 月=99
        assert_eq!(strip_model_date_suffix("gizmo-251200"), None); // 日=00
    }

    #[test]
    fn test_pricing_resolves_volcengine_dated_model_to_bare_seed_row() -> Result<(), AppError> {
        // 回归：火山真实用量带 6 位日期后缀（doubao-seed-2-1-pro-260628），
        // 必须能归一化命中定价表里的裸名 seed 行（doubao-seed-2-1-pro），否则成本显示 $0。
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);

        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES ('doubao-seed-2-1-pro', 'Doubao Seed 2.1 Pro', '0.84', '4.2', '0.17', '0')",
            [],
        )?;

        let row = find_model_pricing_row(&conn, "doubao-seed-2-1-pro-260628")?;
        assert!(
            row.is_some(),
            "带日期的火山模型应通过 6 位日期剥离命中裸名定价行"
        );
        let (input, output, ..) = row.unwrap();
        assert_eq!(input, "0.84");
        assert_eq!(output, "4.2");

        Ok(())
    }

    #[test]
    fn test_prefix_pricing_does_not_match_short_base_model_to_variant() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);

        conn.execute("DELETE FROM model_pricing WHERE model_id LIKE 'gpt-5%'", [])?;
        for (model_id, display_name) in [("gpt-5-mini", "GPT-5 Mini"), ("gpt-5-pro", "GPT-5 Pro")] {
            conn.execute(
                "INSERT INTO model_pricing (
                    model_id, display_name, input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
                ) VALUES (?1, ?2, '1', '2', '0', '0')",
                params![model_id, display_name],
            )?;
        }

        let result = find_model_pricing_row(&conn, "gpt-5")?;
        assert!(
            result.is_none(),
            "缺少 gpt-5 基础定价时，不应前缀误匹配到 gpt-5-mini/gpt-5-pro"
        );

        Ok(())
    }

    #[test]
    fn prefix_lookup_escapes_like_wildcards() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);

        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('gpt-4x1-mini-high', 'Wildcard Bait', '7', '8')",
            [],
        )?;
        assert!(
            find_model_pricing_row(&conn, "gpt-4_1-mini")?.is_none(),
            "'_' in the model id is a literal character, not a LIKE wildcard"
        );

        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('gpt-4_1-mini-high', 'Literal Underscore', '3', '4')",
            [],
        )?;
        let (input, output, ..) = find_model_pricing_row(&conn, "gpt-4_1-mini")?
            .expect("literal underscore prefix row should still match");
        assert_eq!((input.as_str(), output.as_str()), ("3", "4"));

        Ok(())
    }

    #[test]
    fn update_then_backfill_prices_mixed_case_log() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            for (request_id, model) in [
                ("mixed-case-normalized", "gpt-5.5-custom"),
                ("mixed-case-routed", "openai/GPT-5.5-Custom"),
            ] {
                insert_usage_log(
                    &conn, request_id, "codex", "p1", model, "proxy", 1000, 1_000_000, 0, 0, 0,
                    200, "0",
                )?;
            }
        }

        // 与 update_model_pricing 命令同序：保存后按返回的入库 ID 精准回填
        let stored =
            db.upsert_model_pricing("GPT-5.5-Custom", "GPT-5.5 Custom", "2", "8", "0", "0")?;
        assert_eq!(stored, "gpt-5.5-custom");
        assert_eq!(db.backfill_missing_usage_costs_for_model(&stored)?, 2);

        let conn = lock_conn!(db.conn);
        for request_id in ["mixed-case-normalized", "mixed-case-routed"] {
            let total: String = conn.query_row(
                "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = ?1",
                [request_id],
                |row| row.get(0),
            )?;
            assert_cost_eq(&total, "2");
        }

        Ok(())
    }

    #[test]
    fn test_model_pricing_matching() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);

        // 准备额外定价数据，覆盖前缀/后缀清洗场景
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?, ?, ?, ?, ?, ?)",
            params![
                "claude-haiku-4.5",
                "Claude Haiku 4.5",
                "1.0",
                "2.0",
                "0.0",
                "0.0"
            ],
        )?;

        // 测试精确匹配（seed_model_pricing 已预置 claude-sonnet-4-5-20250929）
        let result = find_model_pricing_row(&conn, "claude-sonnet-4-5-20250929")?;
        assert!(
            result.is_some(),
            "应该能精确匹配 claude-sonnet-4-5-20250929"
        );

        // 清洗：去除前缀和冒号后缀
        let result = find_model_pricing_row(&conn, "anthropic/claude-haiku-4.5")?;
        assert!(
            result.is_some(),
            "带前缀的模型 anthropic/claude-haiku-4.5 应能匹配到 claude-haiku-4.5"
        );
        let result = find_model_pricing_row(&conn, "moonshotai/kimi-k2-0905:exa")?;
        assert!(
            result.is_some(),
            "带前缀+冒号后缀的模型应清洗后匹配到 kimi-k2-0905"
        );

        // 清洗：@ 替换为 -（seed_model_pricing 已预置 gpt-5.2-codex-low）
        let result = find_model_pricing_row(&conn, "gpt-5.2-codex@low")?;
        assert!(
            result.is_some(),
            "带 @ 分隔符的模型 gpt-5.2-codex@low 应能匹配到 gpt-5.2-codex-low"
        );
        let result = find_model_pricing_row(&conn, "OpenAI/GPT-5.5@HIGH")?;
        assert!(
            result.is_some(),
            "大小写混合的 GPT-5.5 模型应能归一化匹配到 gpt-5.5-high"
        );
        let result = find_model_pricing_row(&conn, "OpenAI/GPT-5.5-2026-05-14")?;
        assert!(
            result.is_some(),
            "OpenAI 日期后缀模型应能回退到 gpt-5.5 基础定价"
        );
        let result = find_model_pricing_row(&conn, "google/gemini-3-pro-preview-20260514")?;
        assert!(
            result.is_some(),
            "Gemini 日期后缀模型应能回退到 gemini-3-pro-preview 基础定价"
        );

        // Claude Desktop route 短 ID：应通过前缀匹配到带日期的定价
        let result = find_model_pricing_row(&conn, "claude-haiku-4-5")?;
        assert!(
            result.is_some(),
            "Claude Desktop 短路由 claude-haiku-4-5 应能匹配到 claude-haiku-4-5-20251001"
        );
        let result = find_model_pricing_row(&conn, "anthropic/claude-opus-4.8")?;
        assert!(
            result.is_some(),
            "聚合商点号格式 anthropic/claude-opus-4.8 应能匹配到 claude-opus-4-8"
        );

        // Claude Desktop 旧版/异常包装的非 Anthropic route：claude-gpt-5.5 → gpt-5.5
        let result = find_model_pricing_row(&conn, "claude-gpt-5.5")?;
        assert!(
            result.is_some(),
            "带 claude- 包装的非 Anthropic 模型应能剥离后匹配到真实模型定价"
        );

        // Bedrock/Vertex 常见形态：provider 前缀 + -vN 后缀 + :0 修饰
        let result =
            find_model_pricing_row(&conn, "global.anthropic.claude-haiku-4-5-20251001-v1:0")?;
        assert!(
            result.is_some(),
            "Bedrock/Vertex 风格 Claude 模型 ID 应能归一化到基础 Claude 模型定价"
        );
        let result = find_model_pricing_row(&conn, "global.anthropic.claude-opus-4-8-v1:0")?;
        assert!(
            result.is_some(),
            "Bedrock 风格 Claude Opus 4.8 模型 ID 应能归一化到基础 Claude 模型定价"
        );
        let result = find_model_pricing_row(&conn, "claude-opus-4-8@20260527")?;
        assert!(
            result.is_some(),
            "Vertex 风格 Claude Opus 4.8 模型 ID 应能归一化到基础 Claude 模型定价"
        );

        // Reasoning effort 后缀：没有专门价格时回退到基础模型
        let result = find_model_pricing_row(&conn, "gpt-5.4@low")?;
        assert!(
            result.is_some(),
            "缺少专门 effort 价格时应回退到 gpt-5.4 基础模型定价"
        );

        // Kimi Code 是订阅/额度模型，不应伪装成公开按 token 计费模型
        let result = find_model_pricing_row(&conn, "kimi-for-coding")?;
        assert!(result.is_none(), "kimi-for-coding 没有固定 token 单价");

        // 测试不存在的模型
        let result = find_model_pricing_row(&conn, "unknown-model-123")?;
        assert!(result.is_none(), "不应该匹配不存在的模型");

        Ok(())
    }
}

#[cfg(test)]
#[path = "usage_stats_query_tests.rs"]
mod query_tests;

#[cfg(test)]
#[path = "usage_stats_unpriced_tests.rs"]
mod unpriced_tests;

#[cfg(test)]
#[path = "usage_stats_session_tests.rs"]
mod session_tests;

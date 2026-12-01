//! Cost backfill for zero-cost usage rows once pricing becomes available.

use super::pricing_resolve::log_pricing_scope_matches;
use crate::model_id::pricing_candidates as model_pricing_candidates;
use crate::proxy::usage::calculator::{CostBreakdown, CostCalculator, InputTokenSemantics};
use crate::proxy::usage::parser::TokenUsage;
use crate::services::usage_stats::*;

/// Device-local bookkeeping of the full cost backfill (CCS-515).
///
/// * `pricing_table_version` — fingerprint of `model_pricing` when the last
///   full backfill ran;
/// * `cost_backfill_version` — highest `proxy_request_logs.rowid` that run
///   examined.
///
/// With an unchanged pricing table only rows inserted (or replaced, which
/// assigns a new rowid) since then can become priceable, so the next run
/// starts after the watermark; when nothing was inserted it is a no-op.
const BACKFILL_STATE_PRICING_VERSION: &str = "pricing_table_version";
const BACKFILL_STATE_ROWID_WATERMARK: &str = "cost_backfill_version";

/// Stable fingerprint of the pricing table (SHA-256 over every row).
pub(crate) fn pricing_table_version(conn: &Connection) -> Result<String, AppError> {
    use sha2::{Digest, Sha256};
    let mut stmt = conn.prepare(
        "SELECT model_id, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing ORDER BY model_id",
    )?;
    let mut rows = stmt.query([])?;
    let mut hasher = Sha256::new();
    while let Some(row) = rows.next()? {
        for i in 0..5 {
            let value: String = row.get(i)?;
            hasher.update(value.as_bytes());
            hasher.update([0x1f]);
        }
        hasher.update([0x1e]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn read_backfill_state(conn: &Connection, key: &str) -> Result<Option<String>, AppError> {
    conn.query_row(
        "SELECT value FROM usage_backfill_state WHERE key = ?1",
        [key],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| AppError::Database(format!("读取回填状态失败: {e}")))
}

fn write_backfill_state(conn: &Connection, key: &str, value: &str) -> Result<(), AppError> {
    conn.execute(
        "INSERT OR REPLACE INTO usage_backfill_state (key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .map_err(|e| AppError::Database(format!("写入回填状态失败: {e}")))?;
    Ok(())
}

/// Outcome of one backfill run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BackfillStats {
    /// Zero-cost log rows read and considered.
    pub examined: usize,
    /// Rows whose cost was written.
    pub updated: u64,
}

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
        Ok(Self::run_cost_backfill(conn, only_model_id)?.updated)
    }

    /// Backfill worker. A full run (`only_model_id == None`) only examines rows
    /// that were not examined under the current pricing table (see
    /// [`BACKFILL_STATE_PRICING_VERSION`]); with unchanged pricing and no new
    /// rows it does not read any log row at all.
    pub(crate) fn run_cost_backfill(
        conn: &Connection,
        only_model_id: Option<&str>,
    ) -> Result<BackfillStats, AppError> {
        const BASE_SQL: &str =
            "SELECT request_id, provider_id, NULL AS provider_name, app_type, model, request_model,
                        cost_multiplier,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        input_cost_usd, output_cost_usd, cache_read_cost_usd,
                        cache_creation_cost_usd, total_cost_usd, is_streaming, latency_ms,
                        first_token_ms, duration_ms, status_code, error_message, created_at,
                        data_source, pricing_model, input_token_semantics,
                        NULL AS trace_id, NULL AS inbound_key_id, NULL AS routing_explanation,
                        cache_creation_1h_tokens
             FROM proxy_request_logs
             WHERE rowid > ?1 AND rowid <= ?2
               AND CAST(total_cost_usd AS REAL) <= 0
               AND (input_tokens > 0 OR output_tokens > 0
                    OR cache_read_tokens > 0 OR cache_creation_tokens > 0)";

        // 全量回填：定价表未变时只看上次水位之后新增的行（CCS-515）。
        let full_run = if only_model_id.is_none() {
            let version = pricing_table_version(conn)?;
            let max_rowid: i64 = conn
                .query_row(
                    "SELECT COALESCE(MAX(rowid), 0) FROM proxy_request_logs",
                    [],
                    |row| row.get(0),
                )
                .map_err(|e| AppError::Database(format!("读取请求日志水位失败: {e}")))?;
            let unchanged = read_backfill_state(conn, BACKFILL_STATE_PRICING_VERSION)?.as_deref()
                == Some(version.as_str());
            let since = if unchanged {
                read_backfill_state(conn, BACKFILL_STATE_ROWID_WATERMARK)?
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0)
            } else {
                0
            };
            if since >= max_rowid {
                if !unchanged {
                    write_backfill_state(conn, BACKFILL_STATE_PRICING_VERSION, &version)?;
                    write_backfill_state(
                        conn,
                        BACKFILL_STATE_ROWID_WATERMARK,
                        &max_rowid.to_string(),
                    )?;
                }
                return Ok(BackfillStats::default());
            }
            Some((version, since, max_rowid))
        } else {
            None
        };
        let (since, until) = full_run
            .as_ref()
            .map_or((0, i64::MAX), |(_, since, max)| (*since, *max));

        let mut logs = {
            let mut stmt = conn.prepare(BASE_SQL)?;
            let rows = stmt.query_map(params![since, until], row_to_request_log_detail)?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        // 精准回填的行筛选必须与查价层共用 candidates 归一化：SQL 精确匹配会漏掉
        // 以原始别名落库的行（如 openrouter/anthropic/claude-sonnet-4.5:free），
        // 这些行查价时能归一化命中新定价，却在筛选层被挡掉，导致导入定价后
        // 历史成本要等下次全量回填才更新。误纳无害——查不到价的行会被跳过。
        if let Some(model_id) = only_model_id {
            let target = model_pricing_candidates(model_id);
            logs.retain(|log| log_pricing_scope_matches(log, &target));
        }

        let mut stats = BackfillStats {
            examined: logs.len(),
            updated: 0,
        };

        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("启动用量成本回填事务失败: {e}")))?;

        let mut pricing_cache = HashMap::new();
        for log in &mut logs {
            if Self::maybe_backfill_log_costs(&tx, log, &mut pricing_cache)? {
                stats.updated += 1;
            }
        }
        if let Some((version, _, max_rowid)) = &full_run {
            write_backfill_state(&tx, BACKFILL_STATE_PRICING_VERSION, version)?;
            write_backfill_state(&tx, BACKFILL_STATE_ROWID_WATERMARK, &max_rowid.to_string())?;
        }
        tx.commit()
            .map_err(|e| AppError::Database(format!("提交用量成本回填事务失败: {e}")))?;

        if stats.updated > 0 {
            log::info!("已回填 {} 条缺失的用量成本", stats.updated);
        }

        Ok(stats)
    }

    /// 尝试为单条 log 回填成本字段。返回是否实际写入（true=已 UPDATE，false=跳过）。
    pub(super) fn maybe_backfill_log_costs(
        conn: &Connection,
        log: &mut RequestLogDetail,
        pricing_cache: &mut HashMap<String, ModelPricing>,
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

        let pricing = match Self::get_log_model_pricing_cached(conn, pricing_cache, log)? {
            Some(info) => info,
            None => return Ok(false),
        };
        let multiplier =
            rust_decimal::Decimal::from_str(&log.cost_multiplier).unwrap_or_else(|e| {
                log::warn!(
                    "历史用量倍率解析失败 request_id={}: {} - {e}",
                    log.request_id,
                    log.cost_multiplier
                );
                rust_decimal::Decimal::ONE
            });

        // 与实时记账共用 CostCalculator（CCS-604）：输入 token 语义按行落库的
        // input_token_semantics 判定（历史 Codex/Gemini/Grok 行只包含 cache read；
        // total 行还包含 cache write；Claude/Anthropic 是 fresh input），各项成本是
        // 基础成本，倍率只作用于最终总价。
        let usage = TokenUsage {
            input_tokens: log.input_tokens,
            output_tokens: log.output_tokens,
            cache_read_tokens: log.cache_read_tokens,
            cache_creation_tokens: log.cache_creation_tokens,
            // CCS-1004: the stored 1-hour share is priced at the 1-hour rate.
            cache_creation_1h_tokens: log.cache_creation_1h_tokens,
            ..Default::default()
        };
        let semantics =
            InputTokenSemantics::for_stored_row(&log.app_type, log.input_token_semantics);
        let CostBreakdown {
            input_cost,
            output_cost,
            cache_read_cost,
            cache_creation_cost,
            total_cost,
        } = CostCalculator::calculate_with_input_semantics(&usage, &pricing, multiplier, semantics);

        log.input_cost_usd = format!("{input_cost:.6}");
        log.output_cost_usd = format!("{output_cost:.6}");
        log.cache_read_cost_usd = format!("{cache_read_cost:.6}");
        log.cache_creation_cost_usd = format!("{cache_creation_cost:.6}");
        log.total_cost_usd = format!("{total_cost:.6}");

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
        cache: &mut HashMap<String, ModelPricing>,
        model: &str,
    ) -> Result<Option<ModelPricing>, AppError> {
        if let Some(info) = cache.get(model) {
            return Ok(Some(info.clone()));
        }

        let row = find_model_pricing_row(conn, model)?;
        let Some((input, output, cache_read, cache_creation)) = row else {
            return Ok(None);
        };

        let pricing = ModelPricing {
            input_cost_per_million: rust_decimal::Decimal::from_str(&input)
                .map_err(|e| AppError::Database(format!("解析输入价格失败: {e}")))?,
            output_cost_per_million: rust_decimal::Decimal::from_str(&output)
                .map_err(|e| AppError::Database(format!("解析输出价格失败: {e}")))?,
            cache_read_cost_per_million: rust_decimal::Decimal::from_str(&cache_read)
                .map_err(|e| AppError::Database(format!("解析缓存读取价格失败: {e}")))?,
            cache_creation_cost_per_million: rust_decimal::Decimal::from_str(&cache_creation)
                .map_err(|e| AppError::Database(format!("解析缓存写入价格失败: {e}")))?,
        };

        cache.insert(model.to_string(), pricing.clone());
        Ok(Some(pricing))
    }

    fn get_log_model_pricing_cached(
        conn: &Connection,
        cache: &mut HashMap<String, ModelPricing>,
        log: &RequestLogDetail,
    ) -> Result<Option<ModelPricing>, AppError> {
        // 写入时的计价基准已落库（v11+）：回填只按它重算，找不到就保持 0 成本
        // 等补价。不能换用 model/request_model 猜——路由接管 + request 计价模式下
        // 三者可能各不相同（model=上游回显、request_model=客户端别名、
        // pricing_model=实际出站模型），换基准会按错误价格永久固化。
        // 占位符（"" = 未计价错误行 / "unknown"）视同缺失，走历史行逻辑。
        if let Some(pricing_model) = log
            .pricing_model
            .as_deref()
            .filter(|pm| !is_placeholder_pricing_model(pm))
        {
            return Self::get_model_pricing_cached(conn, cache, pricing_model);
        }

        if let Some(pricing) = Self::get_model_pricing_cached(conn, cache, &log.model)? {
            return Ok(Some(pricing));
        }

        // 仅当 model 列是占位符（解析失败留下的 ""/"unknown" 等）时才回退到
        // request_model 定价。model 是真实模型名但缺定价时必须保持 0 成本等待
        // 补价：路由接管下 request_model 是客户端别名（如 claude-sonnet-4-6），
        // 按别名回填会把真实上游模型的 tokens 按错误价格永久固化（行一旦有成本
        // 就不再进入回填范围）。
        if !is_placeholder_pricing_model(&log.model) {
            return Ok(None);
        }

        let Some(request_model) = log.request_model.as_deref() else {
            return Ok(None);
        };
        if request_model == log.model {
            return Ok(None);
        }

        Self::get_model_pricing_cached(conn, cache, request_model)
    }
}

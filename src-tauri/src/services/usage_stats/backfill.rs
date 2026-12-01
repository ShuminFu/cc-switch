//! Cost backfill for usage rows recorded before pricing was known (REF-07).

use super::*;

#[derive(Clone)]
pub(super) struct PricingInfo {
    input: rust_decimal::Decimal,
    output: rust_decimal::Decimal,
    cache_read: rust_decimal::Decimal,
    cache_creation: rust_decimal::Decimal,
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
        Self::backfill_missing_usage_costs_in_rowid_range(conn, only_model_id, None)
    }

    /// FIX-11: the full backfill in bounded chunks of about `batch_rows`
    /// table rows (by rowid), taking the writer lock once per chunk. Each row
    /// is priced independently, so the result equals one full pass.
    pub(crate) fn backfill_missing_usage_costs_batched(
        &self,
        batch_rows: usize,
        stats: &mut crate::database::maintenance::BatchStats,
    ) -> Result<u64, AppError> {
        let batch_rows = batch_rows.max(1) as i64;
        let mut after_rowid = i64::MIN;
        let mut updated = 0u64;
        loop {
            let held = std::time::Instant::now();
            let done = {
                let conn = lock_conn!(self.conn);
                let end: Option<i64> = conn
                    .query_row(
                        "SELECT rowid FROM proxy_request_logs WHERE rowid > ?1
                         ORDER BY rowid LIMIT 1 OFFSET ?2",
                        params![after_rowid, batch_rows - 1],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                let end = end.unwrap_or(i64::MAX);
                updated += Self::backfill_missing_usage_costs_in_rowid_range(
                    &conn,
                    None,
                    Some((after_rowid, end)),
                )?;
                after_rowid = end;
                end == i64::MAX
            };
            stats.record("backfill", held.elapsed());
            if done {
                return Ok(updated);
            }
            stats.pause();
        }
    }

    /// The backfill over rows with `lo < rowid <= hi` (all rows for `None`).
    fn backfill_missing_usage_costs_in_rowid_range(
        conn: &Connection,
        only_model_id: Option<&str>,
        rowid_range: Option<(i64, i64)>,
    ) -> Result<u64, AppError> {
        const BASE_SQL: &str =
            "SELECT request_id, provider_id, NULL AS provider_name, app_type, model, request_model,
                        cost_multiplier,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        input_cost_micros, output_cost_micros, cache_read_cost_micros,
                        cache_creation_cost_micros, total_cost_micros, is_streaming, latency_ms,
                        first_token_ms, duration_ms, status_code, error_message, created_at,
                        data_source, pricing_model, input_token_semantics
             FROM proxy_request_logs
             WHERE total_cost_micros <= 0
               AND (input_tokens > 0 OR output_tokens > 0
                    OR cache_read_tokens > 0 OR cache_creation_tokens > 0)";

        let mut logs = match rowid_range {
            None => {
                let mut stmt = conn.prepare(BASE_SQL)?;
                let rows = stmt.query_map([], row_to_request_log_detail)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            Some((lo, hi)) => {
                let sql = format!("{BASE_SQL} AND rowid > ?1 AND rowid <= ?2");
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map(params![lo, hi], row_to_request_log_detail)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };

        // 精准回填的行筛选必须与查价层共用 candidates 归一化：SQL 精确匹配会漏掉
        // 以原始别名落库的行（如 openrouter/anthropic/claude-sonnet-4.5:free），
        // 这些行查价时能归一化命中新定价，却在筛选层被挡掉，导致导入定价后
        // 历史成本要等下次全量回填才更新。误纳无害——查不到价的行会被跳过。
        if let Some(model_id) = only_model_id {
            let target = model_pricing_candidates(model_id);
            logs.retain(|log| log_pricing_scope_matches(log, &target));
        }

        if logs.is_empty() {
            return Ok(0);
        }

        // IMMEDIATE: the loop reads pricing before its first UPDATE, and a
        // deferred transaction whose read snapshot is overtaken by another
        // connection's commit (the usage-log writer) fails the upgrade with
        // SQLITE_BUSY_SNAPSHOT instead of waiting.
        let tx =
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| AppError::Database(crate::tr!("usage.backfillBeginFailed", e)))?;

        let mut updated = 0u64;
        let mut pricing_cache = HashMap::new();
        for log in &mut logs {
            if Self::maybe_backfill_log_costs(&tx, log, &mut pricing_cache)? {
                updated += 1;
            }
        }
        tx.commit()
            .map_err(|e| AppError::Database(crate::tr!("usage.backfillCommitFailed", e)))?;

        if updated > 0 {
            log::info!("已回填 {updated} 条缺失的用量成本");
        }

        Ok(updated)
    }

    /// 尝试为单条 log 回填成本字段。返回是否实际写入（true=已 UPDATE，false=跳过）。
    pub(super) fn maybe_backfill_log_costs(
        conn: &Connection,
        log: &mut RequestLogDetail,
        pricing_cache: &mut HashMap<String, PricingInfo>,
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

        let million = rust_decimal::Decimal::from(1_000_000u64);

        // 与 CostCalculator::calculate_for_app 保持一致的计算逻辑：
        // 1. 历史 Codex/Gemini 行只包含 cache read；新 total 行还包含 cache write。
        // 2. Claude/Anthropic 的 input_tokens 已经是 fresh input，不能再次扣减
        // 3. 各项成本是基础成本（不含倍率），倍率只作用于最终总价
        // REF-21: the registry says which apps report cache-inclusive input.
        let cache_inclusive_app = crate::apps::input_includes_cache_read(&log.app_type);
        let billable_input_tokens =
            if !cache_inclusive_app || log.input_token_semantics == INPUT_TOKEN_SEMANTICS_FRESH {
                log.input_tokens as u64
            } else if log.input_token_semantics == INPUT_TOKEN_SEMANTICS_TOTAL {
                (log.input_tokens as u64)
                    .saturating_sub(log.cache_read_tokens as u64)
                    .saturating_sub(log.cache_creation_tokens as u64)
            } else {
                // v12 and earlier: input included cache reads but excluded cache writes.
                (log.input_tokens as u64).saturating_sub(log.cache_read_tokens as u64)
            };
        let input_cost =
            rust_decimal::Decimal::from(billable_input_tokens) * pricing.input / million;
        let output_cost =
            rust_decimal::Decimal::from(log.output_tokens as u64) * pricing.output / million;
        let cache_read_cost = rust_decimal::Decimal::from(log.cache_read_tokens as u64)
            * pricing.cache_read
            / million;
        let cache_creation_cost = rust_decimal::Decimal::from(log.cache_creation_tokens as u64)
            * pricing.cache_creation
            / million;
        // 总成本 = 基础成本之和 × 倍率
        let base_total = input_cost + output_cost + cache_read_cost + cache_creation_cost;
        let total_cost = base_total * multiplier;

        // REF-07: stored as integer micro-USD; the API keeps 6-decimal strings.
        let micros = [
            usd_to_micros(input_cost),
            usd_to_micros(output_cost),
            usd_to_micros(cache_read_cost),
            usd_to_micros(cache_creation_cost),
            usd_to_micros(total_cost),
        ];
        log.input_cost_usd = micros_to_usd_string(micros[0]);
        log.output_cost_usd = micros_to_usd_string(micros[1]);
        log.cache_read_cost_usd = micros_to_usd_string(micros[2]);
        log.cache_creation_cost_usd = micros_to_usd_string(micros[3]);
        log.total_cost_usd = micros_to_usd_string(micros[4]);

        conn.execute(
            "UPDATE proxy_request_logs
             SET input_cost_micros = ?1,
                 output_cost_micros = ?2,
                 cache_read_cost_micros = ?3,
                 cache_creation_cost_micros = ?4,
                 total_cost_micros = ?5
             WHERE request_id = ?6",
            params![
                micros[0],
                micros[1],
                micros[2],
                micros[3],
                micros[4],
                log.request_id
            ],
        )
        .map_err(|e| AppError::Database(crate::tr!("usage.updateCostFailed", e)))?;

        Ok(true)
    }

    pub(super) fn get_model_pricing_cached(
        conn: &Connection,
        cache: &mut HashMap<String, PricingInfo>,
        model: &str,
    ) -> Result<Option<PricingInfo>, AppError> {
        if let Some(info) = cache.get(model) {
            return Ok(Some(info.clone()));
        }

        let row = find_model_pricing_row(conn, model)?;
        let Some((input, output, cache_read, cache_creation)) = row else {
            return Ok(None);
        };

        let pricing = PricingInfo {
            input: rust_decimal::Decimal::from_str(&input)
                .map_err(|e| AppError::Database(crate::tr!("usage.parseInputPriceFailed", e)))?,
            output: rust_decimal::Decimal::from_str(&output)
                .map_err(|e| AppError::Database(crate::tr!("usage.parseOutputPriceFailed", e)))?,
            cache_read: rust_decimal::Decimal::from_str(&cache_read).map_err(|e| {
                AppError::Database(crate::tr!("usage.parseCacheReadPriceFailed", e))
            })?,
            cache_creation: rust_decimal::Decimal::from_str(&cache_creation).map_err(|e| {
                AppError::Database(crate::tr!("usage.parseCacheWritePriceFailed", e))
            })?,
        };

        cache.insert(model.to_string(), pricing.clone());
        Ok(Some(pricing))
    }

    pub(super) fn get_log_model_pricing_cached(
        conn: &Connection,
        cache: &mut HashMap<String, PricingInfo>,
        log: &RequestLogDetail,
    ) -> Result<Option<PricingInfo>, AppError> {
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

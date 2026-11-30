//! 历史用量成本回填（零成本行在定价可用后重算，USE-09 / USE-10）。
//!
//! 从 `services/usage_stats.rs` 拆出（REF-25）。

#[allow(unused_imports)]
use super::*;

pub(super) type PricingInfo = ModelPricing;

/// 单行回填的结论（USE-09）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BackfillOutcome {
    /// 已有成本或没有用量，无需处理
    Skipped,
    /// 算出了非零成本（persist 时已写回）
    Priced,
    /// 找到定价但总价为 0（免费模型）
    Free,
    /// 找不到定价
    Unpriced,
}

/// 当前定价表的指纹：任何一行定价的增删改都会改变它。`free` / `unpriced` 结论
/// 绑定指纹存入 `cost_status`，定价变化后这些行自动重新参与回填。
fn pricing_fingerprint(conn: &Connection) -> Result<String, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM model_pricing ORDER BY model_id")
        .map_err(|e| AppError::Database(e.to_string()))?;
    let columns = stmt.column_count();
    let mut rows = stmt
        .query([])
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut text = String::new();
    while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
        for i in 0..columns {
            use rusqlite::types::ValueRef;
            match row
                .get_ref(i)
                .map_err(|e| AppError::Database(e.to_string()))?
            {
                ValueRef::Null => text.push('∅'),
                ValueRef::Integer(v) => text.push_str(&v.to_string()),
                ValueRef::Real(v) => text.push_str(&v.to_string()),
                ValueRef::Text(t) | ValueRef::Blob(t) => text.push_str(&String::from_utf8_lossy(t)),
            }
            text.push('\u{1f}');
        }
        text.push('\u{1e}');
    }
    let digest = crate::services::sync_protocol::sha256_hex(text.as_bytes());
    Ok(digest[..16].to_string())
}

impl Database {
    /// Recalculate stored zero-cost usage rows once pricing becomes available.
    pub(crate) fn backfill_missing_usage_costs(&self) -> Result<u64, AppError> {
        let conn = lock_conn!(self.conn);
        Self::backfill_missing_usage_costs_on_conn(&conn, None)
    }

    /// 仅回填指定 model_id 相关的零成本行；用于单条定价更新后的精准回填。
    /// 按当前定价重算某模型的历史明细成本（USE-10）。
    ///
    /// `apply=false` 只返回预览（受影响行数、旧总价、新总价）；`apply=true` 写回。
    /// 只重算明细行；已汇总进 `usage_daily_rollups` 的旧数据没有逐行 token 结构，保持原值。
    pub fn reprice_model_history(
        &self,
        model_id: &str,
        start_date: Option<i64>,
        end_date: Option<i64>,
        apply: bool,
    ) -> Result<RepriceSummary, AppError> {
        let conn = lock_conn!(self.conn);
        let sql =
            "SELECT request_id, provider_id, NULL AS provider_name, app_type, model, request_model,
                        cost_multiplier,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        input_cost_usd, output_cost_usd, cache_read_cost_usd,
                        cache_creation_cost_usd, total_cost_usd, is_streaming, latency_ms,
                        first_token_ms, duration_ms, status_code, error_message, created_at,
                        data_source, pricing_model, input_token_semantics
             FROM proxy_request_logs
             WHERE (input_tokens > 0 OR output_tokens > 0
                    OR cache_read_tokens > 0 OR cache_creation_tokens > 0)
               AND (?1 IS NULL OR created_at >= ?1)
               AND (?2 IS NULL OR created_at <= ?2)";
        let mut logs = {
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map(params![start_date, end_date], row_to_request_log_detail)?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let target = model_pricing_candidates(model_id);
        logs.retain(|log| log_pricing_scope_matches(log, &target));

        let mut summary = RepriceSummary::default();
        let mut old_total = rust_decimal::Decimal::ZERO;
        let mut new_total = rust_decimal::Decimal::ZERO;
        let mut pricing_cache = HashMap::new();
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("启动重算事务失败: {e}")))?;
        for log in &mut logs {
            let old = rust_decimal::Decimal::from_str(&log.total_cost_usd)
                .unwrap_or(rust_decimal::Decimal::ZERO);
            // 清零后复用回填算法得到按当前价计算的成本（不写库）
            log.total_cost_usd = "0".to_string();
            Self::maybe_backfill_log_costs(&tx, log, &mut pricing_cache, false)?;
            let new = rust_decimal::Decimal::from_str(&log.total_cost_usd)
                .unwrap_or(rust_decimal::Decimal::ZERO);
            if new.is_zero() {
                continue; // 查不到价：保持原值，不计入
            }
            summary.rows += 1;
            old_total += old;
            new_total += new;
            if apply && new != old {
                tx.execute(
                    "UPDATE proxy_request_logs
                     SET input_cost_usd = ?1, output_cost_usd = ?2, cache_read_cost_usd = ?3,
                         cache_creation_cost_usd = ?4, total_cost_usd = ?5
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
                .map_err(|e| AppError::Database(format!("写回重算成本失败: {e}")))?;
                summary.updated += 1;
            }
        }
        tx.commit()
            .map_err(|e| AppError::Database(format!("提交重算事务失败: {e}")))?;
        summary.old_total_usd = format_cost(old_total);
        summary.new_total_usd = format_cost(new_total);
        Ok(summary)
    }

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
        let fingerprint = pricing_fingerprint(conn)?;
        const BASE_SQL: &str =
            "SELECT request_id, provider_id, NULL AS provider_name, app_type, model, request_model,
                        cost_multiplier,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        input_cost_usd, output_cost_usd, cache_read_cost_usd,
                        cache_creation_cost_usd, total_cost_usd, is_streaming, latency_ms,
                        first_token_ms, duration_ms, status_code, error_message, created_at,
                        data_source, pricing_model, input_token_semantics
             FROM proxy_request_logs
             WHERE CAST(total_cost_usd AS REAL) <= 0
               AND (input_tokens > 0 OR output_tokens > 0
                    OR cache_read_tokens > 0 OR cache_creation_tokens > 0)";
        // 周期回填跳过在当前定价下已判定为免费/无定价的行（USE-09）；
        // 精准回填（某模型定价刚更新）仍检查全部候选行
        const SKIP_SETTLED: &str = "
               AND (cost_status IS NULL
                    OR (cost_status <> 'free:' || ?1 AND cost_status <> 'unpriced:' || ?1))";

        let mut logs = {
            if only_model_id.is_some() {
                let mut stmt = conn.prepare(BASE_SQL)?;
                let rows = stmt.query_map([], row_to_request_log_detail)?;
                rows.collect::<Result<Vec<_>, _>>()?
            } else {
                let sql = format!("{BASE_SQL}{SKIP_SETTLED}");
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map([&fingerprint], row_to_request_log_detail)?;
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

        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::Database(format!("启动用量成本回填事务失败: {e}")))?;

        let mut updated = 0u64;
        let mut pricing_cache = HashMap::new();
        for log in &mut logs {
            let status = match Self::maybe_backfill_log_costs(&tx, log, &mut pricing_cache, true)? {
                BackfillOutcome::Priced => {
                    updated += 1;
                    continue;
                }
                BackfillOutcome::Skipped => continue,
                BackfillOutcome::Free => format!("free:{fingerprint}"),
                BackfillOutcome::Unpriced => format!("unpriced:{fingerprint}"),
            };
            tx.execute(
                "UPDATE proxy_request_logs SET cost_status = ?1 WHERE request_id = ?2",
                params![status, log.request_id],
            )
            .map_err(|e| AppError::Database(format!("记录成本状态失败: {e}")))?;
        }
        tx.commit()
            .map_err(|e| AppError::Database(format!("提交用量成本回填事务失败: {e}")))?;

        if updated > 0 {
            log::info!("已回填 {updated} 条缺失的用量成本");
        }

        Ok(updated)
    }

    /// 尝试为单条 log 回填成本字段。返回是否实际写入（true=已 UPDATE，false=跳过）。
    /// 为缺成本的行按落库的计价基准补算成本。
    ///
    /// `persist=false` 用于查询路径：只填充返回值中的展示字段，不写库（USE-09：
    /// 读请求不应产生写锁竞争）。`persist=true` 由周期回填调用；算出的总价为 0
    /// （免费模型）时不写回，避免每轮都重复扫描同一批行。
    pub(super) fn maybe_backfill_log_costs(
        conn: &Connection,
        log: &mut RequestLogDetail,
        pricing_cache: &mut HashMap<String, PricingInfo>,
        persist: bool,
    ) -> Result<BackfillOutcome, AppError> {
        let existing_cost = rust_decimal::Decimal::from_str(&log.total_cost_usd)
            .unwrap_or(rust_decimal::Decimal::ZERO);
        let has_cost = existing_cost > rust_decimal::Decimal::ZERO;
        let has_usage = log.input_tokens > 0
            || log.output_tokens > 0
            || log.cache_read_tokens > 0
            || log.cache_creation_tokens > 0;

        if has_cost || !has_usage {
            return Ok(BackfillOutcome::Skipped);
        }

        let pricing = match Self::get_log_model_pricing_cached(conn, pricing_cache, log)? {
            Some(info) => info,
            None => return Ok(BackfillOutcome::Unpriced),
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
        let cache_inclusive_app =
            crate::services::sql_helpers::is_cache_inclusive_app(log.app_type.as_str());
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
        // 长上下文溢价按本次上下文规模判断（USE-11）；1 小时缓存写入按落库的拆分计价，
        // v17 之前的历史行没有拆分（列为 0），全部按 5 分钟价计算
        let context_tokens = if cache_inclusive_app {
            log.input_tokens as u64
        } else {
            log.input_tokens as u64
                + log.cache_read_tokens as u64
                + log.cache_creation_tokens as u64
        };
        let rates = pricing.effective_rates(context_tokens);
        let input_cost = rust_decimal::Decimal::from(billable_input_tokens) * rates.input / million;
        let output_cost =
            rust_decimal::Decimal::from(log.output_tokens as u64) * rates.output / million;
        let cache_read_cost =
            rust_decimal::Decimal::from(log.cache_read_tokens as u64) * rates.cache_read / million;
        let one_hour_tokens = if log.cache_creation_tokens > 0 {
            conn.query_row(
                "SELECT cache_creation_1h_tokens FROM proxy_request_logs WHERE request_id = ?1",
                [&log.request_id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64
        } else {
            0
        };
        let cache_creation_cost = ModelPricing::cache_creation_cost(
            &rates,
            log.cache_creation_tokens as u64,
            one_hour_tokens,
        );
        // 总成本 = 基础成本之和 × 倍率
        let base_total = input_cost + output_cost + cache_read_cost + cache_creation_cost;
        let total_cost = base_total * multiplier;

        // 至少 6 位小数，但不再截断更多位（USE-09）：$0.0000123 这类小额不会被四舍五入成 0
        log.input_cost_usd = format_cost(input_cost);
        log.output_cost_usd = format_cost(output_cost);
        log.cache_read_cost_usd = format_cost(cache_read_cost);
        log.cache_creation_cost_usd = format_cost(cache_creation_cost);
        log.total_cost_usd = format_cost(total_cost);

        if total_cost.is_zero() {
            return Ok(BackfillOutcome::Free);
        }
        if !persist {
            return Ok(BackfillOutcome::Priced);
        }

        conn.execute(
            "UPDATE proxy_request_logs
             SET input_cost_usd = ?1,
                 output_cost_usd = ?2,
                 cache_read_cost_usd = ?3,
                 cache_creation_cost_usd = ?4,
                 total_cost_usd = ?5,
                 cost_status = 'priced'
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

        Ok(BackfillOutcome::Priced)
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
        let Some(row) = row else {
            return Ok(None);
        };

        let pricing = row
            .to_model_pricing()
            .map_err(|e| AppError::Database(format!("解析模型定价失败: {e}")))?;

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

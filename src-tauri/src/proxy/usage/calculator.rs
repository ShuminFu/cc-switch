//! Cost Calculator - 计算 API 请求成本
//!
//! 使用高精度 Decimal 类型避免浮点数精度问题

use super::parser::TokenUsage;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

/// 成本明细
#[derive(Debug, Clone)]
pub struct CostBreakdown {
    pub input_cost: Decimal,
    pub output_cost: Decimal,
    pub cache_read_cost: Decimal,
    pub cache_creation_cost: Decimal,
    pub total_cost: Decimal,
}

/// 模型定价信息
#[derive(Debug, Clone)]
pub struct ModelPricing {
    pub input_cost_per_million: Decimal,
    pub output_cost_per_million: Decimal,
    pub cache_read_cost_per_million: Decimal,
    pub cache_creation_cost_per_million: Decimal,
}

/// How a stored / reported `input_tokens` relates to the cache counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputTokenSemantics {
    /// `input_tokens` excludes cache reads and writes (Claude/Anthropic).
    Fresh,
    /// `input_tokens` includes cache reads and writes (OpenAI Responses, Gemini).
    Total,
    /// Rows written before schema v13 by cache-inclusive apps: `input_tokens`
    /// includes cache reads but not cache writes.
    LegacyIncludesCacheRead,
}

/// Apps whose upstream `input_tokens` include the cached portion.
pub fn is_cache_inclusive_app(app_type: &str) -> bool {
    matches!(app_type, "codex" | "gemini" | "grokbuild")
}

impl InputTokenSemantics {
    /// Semantics of usage reported live by the proxy for `app_type`.
    pub fn for_app(app_type: &str) -> Self {
        if is_cache_inclusive_app(app_type) {
            Self::Total
        } else {
            Self::Fresh
        }
    }

    /// Semantics of a stored `proxy_request_logs` row, from its `app_type` and
    /// `input_token_semantics` column (see `services::sql_helpers`).
    pub fn for_stored_row(app_type: &str, stored: i64) -> Self {
        use crate::services::sql_helpers::{
            INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_TOTAL,
        };
        if stored == INPUT_TOKEN_SEMANTICS_FRESH || !is_cache_inclusive_app(app_type) {
            Self::Fresh
        } else if stored == INPUT_TOKEN_SEMANTICS_TOTAL {
            Self::Total
        } else {
            Self::LegacyIncludesCacheRead
        }
    }

    /// Input tokens billed at the input price.
    pub(crate) fn billable_input(self, usage: &TokenUsage) -> u32 {
        match self {
            Self::Fresh => usage.input_tokens,
            Self::Total => usage
                .input_tokens
                .saturating_sub(usage.cache_read_tokens)
                .saturating_sub(usage.cache_creation_tokens),
            Self::LegacyIncludesCacheRead => {
                usage.input_tokens.saturating_sub(usage.cache_read_tokens)
            }
        }
    }
}

/// 成本计算器
pub struct CostCalculator;

impl CostCalculator {
    /// 计算请求成本
    ///
    /// # 参数
    /// - `usage`: Token 使用量
    /// - `pricing`: 模型定价
    /// - `cost_multiplier`: 成本倍数 (provider 自定义)
    ///
    /// # 计算逻辑
    /// - input_cost: input_tokens × 输入价格
    /// - cache_read_cost: cache_read_tokens × 缓存读取价格
    /// - Claude/Anthropic 的 input_tokens 已经不包含 cache_read_tokens
    /// - total_cost: 各项成本之和 × 倍率（倍率只作用于最终总价）
    pub fn calculate(
        usage: &TokenUsage,
        pricing: &ModelPricing,
        cost_multiplier: Decimal,
    ) -> CostBreakdown {
        Self::calculate_with_input_semantics(
            usage,
            pricing,
            cost_multiplier,
            InputTokenSemantics::Fresh,
        )
    }

    /// 按 app_type 选择输入 token 语义后计算成本。
    ///
    /// Codex/OpenAI Responses 与 Gemini 的输入 token 字段包含 cache read 部分；
    /// Claude/Anthropic 的 input_tokens 已经是 fresh input。
    pub fn calculate_for_app(
        app_type: &str,
        usage: &TokenUsage,
        pricing: &ModelPricing,
        cost_multiplier: Decimal,
    ) -> CostBreakdown {
        Self::calculate_with_input_semantics(
            usage,
            pricing,
            cost_multiplier,
            InputTokenSemantics::for_app(app_type),
        )
    }

    /// 按给定的输入 token 语义计算成本（实时记账与历史回填共用，CCS-604）。
    pub fn calculate_with_input_semantics(
        usage: &TokenUsage,
        pricing: &ModelPricing,
        cost_multiplier: Decimal,
        semantics: InputTokenSemantics,
    ) -> CostBreakdown {
        let million = Decimal::from(1_000_000);

        // OpenAI/Gemini 风格的 input_tokens 包含缓存读取和写入，需要扣除后再按输入价计费；
        // Claude/Anthropic 风格的 input_tokens 已经是 fresh input，不能再次扣减。
        let billable_input_tokens = semantics.billable_input(usage);

        // 各项基础成本（不含倍率）
        let input_cost =
            Decimal::from(billable_input_tokens) * pricing.input_cost_per_million / million;
        let output_cost =
            Decimal::from(usage.output_tokens) * pricing.output_cost_per_million / million;
        let cache_read_cost =
            Decimal::from(usage.cache_read_tokens) * pricing.cache_read_cost_per_million / million;
        // CCS-1004: 1-hour cache writes cost more than 5-minute ones.
        let one_hour = usage
            .cache_creation_1h_tokens
            .min(usage.cache_creation_tokens);
        let five_min = usage.cache_creation_tokens - one_hour;
        let cache_creation_cost = (Decimal::from(five_min)
            * pricing.cache_creation_cost_per_million
            + Decimal::from(one_hour) * pricing.cache_creation_1h_cost_per_million())
            / million;

        // 总成本 = 各项基础成本之和 × 倍率
        let base_total = input_cost + output_cost + cache_read_cost + cache_creation_cost;
        let total_cost = base_total * cost_multiplier;

        CostBreakdown {
            input_cost,
            output_cost,
            cache_read_cost,
            cache_creation_cost,
            total_cost,
        }
    }

    /// 尝试计算成本，如果模型未知则返回 None
    #[allow(dead_code)]
    pub fn try_calculate(
        usage: &TokenUsage,
        pricing: Option<&ModelPricing>,
        cost_multiplier: Decimal,
    ) -> Option<CostBreakdown> {
        pricing.map(|p| Self::calculate(usage, p, cost_multiplier))
    }

    pub fn try_calculate_for_app(
        app_type: &str,
        usage: &TokenUsage,
        pricing: Option<&ModelPricing>,
        cost_multiplier: Decimal,
    ) -> Option<CostBreakdown> {
        pricing.map(|p| Self::calculate_for_app(app_type, usage, p, cost_multiplier))
    }
}

impl ModelPricing {
    /// 从字符串创建定价信息
    pub fn from_strings(
        input: &str,
        output: &str,
        cache_read: &str,
        cache_creation: &str,
    ) -> Result<Self, rust_decimal::Error> {
        Ok(Self {
            input_cost_per_million: Decimal::from_str(input)?,
            output_cost_per_million: Decimal::from_str(output)?,
            cache_read_cost_per_million: Decimal::from_str(cache_read)?,
            cache_creation_cost_per_million: Decimal::from_str(cache_creation)?,
        })
    }

    /// Price of 1-hour prompt-cache writes (CCS-1004): 2x the input price,
    /// as Anthropic bills them (5-minute writes are 1.25x and use
    /// `cache_creation_cost_per_million`).
    pub fn cache_creation_1h_cost_per_million(&self) -> Decimal {
        self.input_cost_per_million * CACHE_WRITE_1H_INPUT_MULTIPLIER
    }
}

/// 1-hour cache writes cost this many times the input price.
pub const CACHE_WRITE_1H_INPUT_MULTIPLIER: Decimal = Decimal::TWO;

/// The `model_pricing` table in memory (CCS-1213): the one pricing engine
/// for routing (`least_cost`), shadow comparisons and admission estimates.
/// [`Self::resolve`] picks a row exactly like usage pricing
/// (`find_model_pricing_row`): the exact candidates first, then the shortest
/// `<candidate>-…` row for families that allow a prefix match.
#[derive(Debug, Default, Clone)]
pub struct PricingTable {
    exact: HashMap<String, ModelPricing>,
    /// Lower-cased id → stored id: the prefix index (`LIKE` ignores ASCII case).
    by_prefix: BTreeMap<String, String>,
}

impl PricingTable {
    pub fn from_rows(rows: impl IntoIterator<Item = (String, ModelPricing)>) -> Self {
        let mut table = Self::default();
        for (id, pricing) in rows {
            table.by_prefix.insert(id.to_ascii_lowercase(), id.clone());
            table.exact.insert(id, pricing);
        }
        table
    }

    /// Reads every `model_pricing` row; unparseable rows are skipped (usage
    /// pricing fails on them too).
    pub fn load(conn: &rusqlite::Connection) -> Result<Self, crate::error::AppError> {
        let db_err = |e: rusqlite::Error| crate::error::AppError::Database(e.to_string());
        let mut stmt = conn
            .prepare(
                "SELECT model_id, input_cost_per_million, output_cost_per_million,
                        cache_read_cost_per_million, cache_creation_cost_per_million
                 FROM model_pricing",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(db_err)?
            .filter_map(Result::ok)
            .filter_map(|(id, input, output, read, write)| {
                Some((
                    id,
                    ModelPricing::from_strings(&input, &output, &read, &write).ok()?,
                ))
            })
            .collect::<Vec<_>>();
        Ok(Self::from_rows(rows))
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty()
    }

    /// The pricing of `model`, resolved like usage pricing.
    pub fn resolve(&self, model: &str) -> Option<&ModelPricing> {
        let candidates = crate::model_id::pricing_candidates(model);
        if let Some(found) = candidates.iter().find_map(|c| self.exact.get(c)) {
            return Some(found);
        }
        candidates
            .iter()
            .filter(|c| crate::services::usage_stats::should_try_pricing_prefix_match(c))
            .find_map(|candidate| {
                let prefix = format!("{}-", candidate.to_ascii_lowercase());
                self.by_prefix
                    .range(prefix.clone()..)
                    .take_while(|(lower, _)| lower.starts_with(&prefix))
                    .min_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.1.cmp(b.1)))
                    .and_then(|(_, id)| self.exact.get(id))
            })
    }

    /// Cost of `usage` on `model` for `app_type`, exactly as the usage
    /// writer prices a row (`None` when the model has no price).
    pub fn cost(
        &self,
        app_type: &str,
        model: &str,
        usage: &TokenUsage,
        multiplier: Decimal,
    ) -> Option<CostBreakdown> {
        self.resolve(model)
            .map(|pricing| CostCalculator::calculate_for_app(app_type, usage, pricing, multiplier))
    }
}

/// Expected USD cost of one request of `input_tokens` prompt tokens and
/// `output_tokens` completion tokens on `pricing`, when a share
/// `cache_hit_ratio` (0–1) of the prompt is read from the prompt cache
/// (CCS-1213: `least_cost` ranks by this, not by list prices).
pub fn expected_request_cost(
    pricing: &ModelPricing,
    input_tokens: u64,
    output_tokens: u64,
    cache_hit_ratio: f64,
    multiplier: Decimal,
) -> f64 {
    use rust_decimal::prelude::ToPrimitive;
    let to_f64 = |d: Decimal| d.to_f64().unwrap_or(0.0);
    let hit = if cache_hit_ratio.is_finite() {
        cache_hit_ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let input = to_f64(pricing.input_cost_per_million);
    let read = to_f64(pricing.cache_read_cost_per_million);
    let output = to_f64(pricing.output_cost_per_million);
    let prompt = input_tokens as f64 * ((1.0 - hit) * input + hit * read);
    (prompt + output_tokens as f64 * output) / 1_000_000.0 * to_f64(multiplier)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CCS-1004 AC: a golden body with 1,000 1-hour cache-write tokens is
    /// priced at the 1-hour rate (2x input); a mixed 5 m / 1 h body is split.
    #[test]
    fn one_hour_cache_writes_are_priced_at_the_one_hour_rate() {
        let pricing = ModelPricing::from_strings("3", "15", "0.3", "3.75").unwrap();
        let body = serde_json::json!({
            "id": "msg_1h",
            "model": "claude-test",
            "usage": {
                "input_tokens": 0,
                "output_tokens": 0,
                "cache_creation_input_tokens": 1000,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 0,
                    "ephemeral_1h_input_tokens": 1000
                }
            }
        });
        let usage = TokenUsage::from_claude_response(&body).unwrap();
        assert_eq!(usage.cache_creation_tokens, 1000);
        assert_eq!(usage.cache_creation_1h_tokens, 1000);
        let cost = CostCalculator::calculate(&usage, &pricing, Decimal::ONE);
        // 1000 * $6 / M
        assert_eq!(
            cost.cache_creation_cost,
            Decimal::from_str("0.006").unwrap()
        );
        assert_eq!(cost.total_cost, Decimal::from_str("0.006").unwrap());

        let mixed = serde_json::json!({
            "usage": {
                "input_tokens": 10,
                "output_tokens": 0,
                "cache_creation_input_tokens": 3000,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 2000,
                    "ephemeral_1h_input_tokens": 1000
                }
            }
        });
        let usage = TokenUsage::from_claude_response(&mixed).unwrap();
        assert_eq!(usage.cache_creation_tokens, 3000);
        assert_eq!(usage.cache_creation_1h_tokens, 1000);
        let cost = CostCalculator::calculate(&usage, &pricing, Decimal::ONE);
        // 2000 * $3.75 / M + 1000 * $6 / M = 0.0075 + 0.006
        assert_eq!(
            cost.cache_creation_cost,
            Decimal::from_str("0.0135").unwrap()
        );

        // Breakdown without the total field: the total is 5 m + 1 h.
        let breakdown_only = serde_json::json!({
            "usage": {
                "input_tokens": 0,
                "output_tokens": 0,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 200,
                    "ephemeral_1h_input_tokens": 100
                }
            }
        });
        let usage = TokenUsage::from_claude_response(&breakdown_only).unwrap();
        assert_eq!(
            (usage.cache_creation_tokens, usage.cache_creation_1h_tokens),
            (300, 100)
        );
    }

    /// CCS-1004: streaming usage carries the split too.
    #[test]
    fn one_hour_cache_writes_are_parsed_from_streams() {
        let events = vec![
            serde_json::json!({
                "type": "message_start",
                "message": {
                    "id": "msg_s",
                    "model": "claude-test",
                    "usage": {
                        "input_tokens": 5,
                        "output_tokens": 1,
                        "cache_creation_input_tokens": 1500,
                        "cache_creation": {
                            "ephemeral_5m_input_tokens": 500,
                            "ephemeral_1h_input_tokens": 1000
                        }
                    }
                }
            }),
            serde_json::json!({
                "type": "message_delta",
                "usage": {"output_tokens": 7}
            }),
        ];
        let usage = TokenUsage::from_claude_stream_events(&events).unwrap();
        assert_eq!(usage.cache_creation_tokens, 1500);
        assert_eq!(usage.cache_creation_1h_tokens, 1000);
        assert_eq!(usage.output_tokens, 7);
    }

    #[test]
    fn test_cost_calculation() {
        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 200,
            cache_creation_tokens: 100,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };

        let pricing = ModelPricing::from_strings("3.0", "15.0", "0.3", "3.75").unwrap();
        let multiplier = Decimal::from_str("1.0").unwrap();

        let cost = CostCalculator::calculate(&usage, &pricing, multiplier);

        // Claude/Anthropic 语义：input_tokens 已经不含 cache_read_tokens
        // input: 1000 * 3.0 / 1M = 0.003
        assert_eq!(cost.input_cost, Decimal::from_str("0.003").unwrap());
        // output: 500 * 15.0 / 1M = 0.0075
        assert_eq!(cost.output_cost, Decimal::from_str("0.0075").unwrap());
        // cache_read: 200 * 0.3 / 1M = 0.00006
        assert_eq!(cost.cache_read_cost, Decimal::from_str("0.00006").unwrap());
        // cache_creation: 100 * 3.75 / 1M = 0.000375
        assert_eq!(
            cost.cache_creation_cost,
            Decimal::from_str("0.000375").unwrap()
        );
        // total: 0.003 + 0.0075 + 0.00006 + 0.000375 = 0.010935
        assert_eq!(cost.total_cost, Decimal::from_str("0.010935").unwrap());
    }

    #[test]
    fn test_cost_calculation_for_cache_inclusive_app() {
        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 200,
            cache_creation_tokens: 100,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };

        let pricing = ModelPricing::from_strings("3.0", "15.0", "0.3", "3.75").unwrap();
        let multiplier = Decimal::from_str("1.0").unwrap();

        let cost = CostCalculator::calculate_for_app("codex", &usage, &pricing, multiplier);

        // Codex/OpenAI 语义：input_tokens 包含 cache read/write，两桶都需扣除。
        assert_eq!(cost.input_cost, Decimal::from_str("0.0021").unwrap());
        assert_eq!(cost.output_cost, Decimal::from_str("0.0075").unwrap());
        assert_eq!(cost.cache_read_cost, Decimal::from_str("0.00006").unwrap());
        assert_eq!(
            cost.cache_creation_cost,
            Decimal::from_str("0.000375").unwrap()
        );
        assert_eq!(cost.total_cost, Decimal::from_str("0.010035").unwrap());
    }

    #[test]
    fn grokbuild_does_not_double_bill_cached_input() {
        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 0,
            cache_read_tokens: 600,
            cache_creation_tokens: 0,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };
        let pricing = ModelPricing::from_strings("10", "0", "1", "0").unwrap();

        let cost = CostCalculator::calculate_for_app("grokbuild", &usage, &pricing, Decimal::ONE);

        assert_eq!(cost.input_cost, Decimal::from_str("0.004").unwrap());
        assert_eq!(cost.cache_read_cost, Decimal::from_str("0.0006").unwrap());
        assert_eq!(cost.total_cost, Decimal::from_str("0.0046").unwrap());
    }

    #[test]
    fn test_cost_multiplier() {
        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };

        let pricing = ModelPricing::from_strings("3.0", "15.0", "0", "0").unwrap();
        let multiplier = Decimal::from_str("1.5").unwrap();

        let cost = CostCalculator::calculate(&usage, &pricing, multiplier);

        // input_cost: 基础价格（不含倍率）= 1000 * 3.0 / 1M = 0.003
        assert_eq!(cost.input_cost, Decimal::from_str("0.003").unwrap());
        // total_cost: 基础价格 × 倍率 = 0.003 * 1.5 = 0.0045
        assert_eq!(cost.total_cost, Decimal::from_str("0.0045").unwrap());
    }

    #[test]
    fn test_unknown_model_handling() {
        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };

        let multiplier = Decimal::from_str("1.0").unwrap();
        let cost = CostCalculator::try_calculate(&usage, None, multiplier);

        assert!(cost.is_none());
    }

    #[test]
    fn test_decimal_precision() {
        let usage = TokenUsage {
            input_tokens: 1,
            output_tokens: 1,
            cache_read_tokens: 1,
            cache_creation_tokens: 1,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };

        let pricing = ModelPricing::from_strings("0.075", "0.3", "0.01875", "0.075").unwrap();
        let multiplier = Decimal::from_str("1.0").unwrap();

        let cost = CostCalculator::calculate(&usage, &pricing, multiplier);

        // 验证高精度计算
        assert!(cost.total_cost > Decimal::ZERO);
        assert!(cost.total_cost.to_string().len() > 2); // 确保保留了小数位
    }

    /// CCS-1213: the in-memory table resolves a model exactly like usage
    /// pricing (exact candidates, then the shortest prefix row only for
    /// families that allow it), so `gpt-4` never borrows `gpt-4-32k`.
    #[test]
    fn pricing_table_resolves_like_usage_pricing() {
        let db = crate::database::Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("DELETE FROM model_pricing", []).unwrap();
            for (id, input) in [
                ("gpt-4-32k", "60"),
                ("claude-sonnet-4-5-20250929", "3"),
                ("claude-sonnet-4-5-20251201-preview", "9"),
                ("model-a", "1"),
            ] {
                conn.execute(
                    "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                         output_cost_per_million, cache_read_cost_per_million,
                         cache_creation_cost_per_million)
                     VALUES (?1, ?1, ?2, '2', '0.1', '1.25')",
                    rusqlite::params![id, input],
                )
                .unwrap();
            }
        }
        let table = {
            let conn = db.conn.lock().unwrap();
            PricingTable::load(&conn).unwrap()
        };
        let conn = db.conn.lock().unwrap();
        for model in [
            "gpt-4",
            "claude-sonnet-4-5",
            "anthropic/claude-sonnet-4.5",
            "model-a",
            "MODEL-A",
            "unknown-model",
        ] {
            let sql = crate::services::usage_stats::find_model_pricing(&conn, model)
                .map(|p| p.input_cost_per_million);
            let memory = table.resolve(model).map(|p| p.input_cost_per_million);
            assert_eq!(memory, sql, "{model}");
        }
        assert!(table.resolve("gpt-4").is_none());
        assert_eq!(
            table
                .resolve("claude-sonnet-4-5")
                .map(|p| p.input_cost_per_million),
            Some(Decimal::from(3))
        );
    }

    /// CCS-1213: the table prices usage with the calculator, cache tiers
    /// included; `expected_request_cost` weighs cache reads by hit ratio.
    #[test]
    fn pricing_table_costs_match_the_calculator() {
        let pricing = ModelPricing::from_strings("3", "15", "0.3", "3.75").unwrap();
        let table = PricingTable::from_rows([("model-a".to_string(), pricing.clone())]);
        let usage = TokenUsage {
            input_tokens: 10,
            output_tokens: 5,
            cache_read_tokens: 1_000,
            cache_creation_tokens: 200,
            ..Default::default()
        };
        let direct = CostCalculator::calculate_for_app("claude", &usage, &pricing, Decimal::TWO);
        let via_table = table
            .cost("claude", "model-a", &usage, Decimal::TWO)
            .unwrap();
        assert_eq!(via_table.total_cost, direct.total_cost);
        let cold = expected_request_cost(&pricing, 1_000_000, 0, 0.0, Decimal::ONE);
        let warm = expected_request_cost(&pricing, 1_000_000, 0, 1.0, Decimal::ONE);
        assert!((cold - 3.0).abs() < 1e-9);
        assert!((warm - 0.3).abs() < 1e-9);
    }
}

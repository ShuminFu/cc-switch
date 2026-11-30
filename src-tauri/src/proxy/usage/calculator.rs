//! Cost Calculator - 计算 API 请求成本
//!
//! 使用高精度 Decimal 类型避免浮点数精度问题

use super::parser::TokenUsage;
use rust_decimal::Decimal;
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
    /// 长上下文阈值（USE-11）：单次请求的上下文 token 超过它时按溢价计费
    pub long_context_threshold: Option<u64>,
    pub long_context_input_cost_per_million: Option<Decimal>,
    pub long_context_output_cost_per_million: Option<Decimal>,
    /// 1 小时缓存写入单价（USE-11）；未配置时与 5 分钟写入同价
    pub cache_creation_1h_cost_per_million: Option<Decimal>,
}

/// 一次请求实际使用的单价（已应用长上下文溢价）
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveRates {
    pub input: Decimal,
    pub output: Decimal,
    pub cache_read: Decimal,
    pub cache_creation_5m: Decimal,
    pub cache_creation_1h: Decimal,
}

impl ModelPricing {
    /// 按本次请求的上下文 token 数选出单价。
    ///
    /// 超过长上下文阈值时输入/输出改用溢价单价；缓存读写按输入溢价同比放大
    /// （与 Anthropic 1M 上下文的计费方式一致）。
    pub fn effective_rates(&self, context_tokens: u64) -> EffectiveRates {
        let long = self
            .long_context_threshold
            .is_some_and(|threshold| context_tokens > threshold);
        let input = if long {
            self.long_context_input_cost_per_million
                .unwrap_or(self.input_cost_per_million)
        } else {
            self.input_cost_per_million
        };
        let output = if long {
            self.long_context_output_cost_per_million
                .unwrap_or(self.output_cost_per_million)
        } else {
            self.output_cost_per_million
        };
        let scale = if long && !self.input_cost_per_million.is_zero() {
            input / self.input_cost_per_million
        } else {
            Decimal::ONE
        };
        EffectiveRates {
            input,
            output,
            cache_read: self.cache_read_cost_per_million * scale,
            cache_creation_5m: self.cache_creation_cost_per_million * scale,
            cache_creation_1h: self
                .cache_creation_1h_cost_per_million
                .unwrap_or(self.cache_creation_cost_per_million)
                * scale,
        }
    }

    /// 按费率计算缓存写入成本：1h 部分单独计价，其余按 5 分钟价
    pub fn cache_creation_cost(
        rates: &EffectiveRates,
        cache_creation_tokens: u64,
        cache_creation_1h_tokens: u64,
    ) -> Decimal {
        let million = Decimal::from(1_000_000);
        let one_hour = cache_creation_1h_tokens.min(cache_creation_tokens);
        let five_min = cache_creation_tokens - one_hour;
        (Decimal::from(five_min) * rates.cache_creation_5m
            + Decimal::from(one_hour) * rates.cache_creation_1h)
            / million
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
        Self::calculate_with_cache_semantics(usage, pricing, cost_multiplier, false)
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
        let input_includes_cache_read =
            crate::services::sql_helpers::is_cache_inclusive_app(app_type);
        Self::calculate_with_cache_semantics(
            usage,
            pricing,
            cost_multiplier,
            input_includes_cache_read,
        )
    }

    fn calculate_with_cache_semantics(
        usage: &TokenUsage,
        pricing: &ModelPricing,
        cost_multiplier: Decimal,
        input_includes_cache_read: bool,
    ) -> CostBreakdown {
        let million = Decimal::from(1_000_000);

        // OpenAI/Gemini 风格的 input_tokens 包含缓存读取和写入，需要扣除后再按输入价计费；
        // Claude/Anthropic 风格的 input_tokens 已经是 fresh input，不能再次扣减。
        let billable_input_tokens = if input_includes_cache_read {
            usage
                .input_tokens
                .saturating_sub(usage.cache_read_tokens)
                .saturating_sub(usage.cache_creation_tokens)
        } else {
            usage.input_tokens
        };

        // 本次请求的上下文规模：决定是否触发长上下文溢价（USE-11）
        let context_tokens = if input_includes_cache_read {
            u64::from(usage.input_tokens)
        } else {
            u64::from(usage.input_tokens)
                + u64::from(usage.cache_read_tokens)
                + u64::from(usage.cache_creation_tokens)
        };
        let rates = pricing.effective_rates(context_tokens);

        // 各项基础成本（不含倍率）
        let input_cost = Decimal::from(billable_input_tokens) * rates.input / million;
        let output_cost = Decimal::from(usage.output_tokens) * rates.output / million;
        let cache_read_cost = Decimal::from(usage.cache_read_tokens) * rates.cache_read / million;
        let cache_creation_cost = ModelPricing::cache_creation_cost(
            &rates,
            u64::from(usage.cache_creation_tokens),
            u64::from(usage.cache_creation_1h_tokens),
        );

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
            long_context_threshold: None,
            long_context_input_cost_per_million: None,
            long_context_output_cost_per_million: None,
            cache_creation_1h_cost_per_million: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cost_calculation() {
        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 200,
            cache_creation_tokens: 100,
            cache_creation_1h_tokens: 0,
            model: None,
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
            cache_creation_1h_tokens: 0,
            model: None,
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
            cache_creation_1h_tokens: 0,
            model: None,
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
            cache_creation_1h_tokens: 0,
            model: None,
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
            cache_creation_1h_tokens: 0,
            model: None,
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
            cache_creation_1h_tokens: 0,
            model: None,
            message_id: None,
        };

        let pricing = ModelPricing::from_strings("0.075", "0.3", "0.01875", "0.075").unwrap();
        let multiplier = Decimal::from_str("1.0").unwrap();

        let cost = CostCalculator::calculate(&usage, &pricing, multiplier);

        // 验证高精度计算
        assert!(cost.total_cost > Decimal::ZERO);
        assert!(cost.total_cost.to_string().len() > 2); // 确保保留了小数位
    }

    #[test]
    fn long_context_and_one_hour_cache_are_priced_at_premium_rates() {
        let mut pricing = ModelPricing::from_strings("3", "15", "0.3", "3.75").unwrap();
        pricing.long_context_threshold = Some(200_000);
        pricing.long_context_input_cost_per_million = Some(Decimal::from(6));
        pricing.long_context_output_cost_per_million = Some(Decimal::from_str("22.5").unwrap());
        pricing.cache_creation_1h_cost_per_million = Some(Decimal::from(6));

        // Sonnet 1M：300k 输入 → 溢价
        let usage = TokenUsage {
            input_tokens: 300_000,
            output_tokens: 1_000,
            ..Default::default()
        };
        let cost = CostCalculator::calculate(&usage, &pricing, Decimal::ONE);
        assert_eq!(cost.input_cost, Decimal::from_str("1.8").unwrap());
        assert_eq!(cost.output_cost, Decimal::from_str("0.0225").unwrap());

        // 低于阈值 → 标准价；1h 缓存写入单独计价
        let usage = TokenUsage {
            input_tokens: 1_000,
            cache_creation_tokens: 2_000,
            cache_creation_1h_tokens: 1_000,
            ..Default::default()
        };
        let cost = CostCalculator::calculate(&usage, &pricing, Decimal::ONE);
        assert_eq!(cost.input_cost, Decimal::from_str("0.003").unwrap());
        // 1000 × 3.75 + 1000 × 6 = 9750 / 1M
        assert_eq!(
            cost.cache_creation_cost,
            Decimal::from_str("0.00975").unwrap()
        );
    }
}

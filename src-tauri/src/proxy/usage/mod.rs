//! Proxy Usage Tracking Module
//!
//! 提供 API 请求的使用量跟踪、成本计算和日志记录功能

pub mod calculator;
pub mod collector;
pub mod logger;
pub mod parser;
pub(crate) mod pricing_cache;
pub(crate) mod recorder;
pub(crate) mod writer;

// 仅导出内部使用的类型,避免未使用警告
#[allow(unused_imports)]
pub use calculator::{CostBreakdown, CostCalculator, ModelPricing};
#[allow(unused_imports)]
pub use logger::{RequestLog, UsageLogger};
#[allow(unused_imports)]
pub use parser::{ApiType, TokenUsage};

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    /// The module's re-exports are the public surface used by handlers.
    #[test]
    fn reexported_calculator_computes_costs() {
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 500_000,
            ..Default::default()
        };
        let pricing = ModelPricing {
            input_cost_per_million: Decimal::from_str("3").unwrap(),
            output_cost_per_million: Decimal::from_str("15").unwrap(),
            cache_read_cost_per_million: Decimal::ZERO,
            cache_creation_cost_per_million: Decimal::ZERO,
        };
        let cost: CostBreakdown = CostCalculator::calculate(&usage, &pricing, Decimal::ONE);
        assert_eq!(cost.total_cost, Decimal::from_str("10.5").unwrap());

        let doubled = CostCalculator::calculate(&usage, &pricing, Decimal::from(2));
        assert_eq!(doubled.total_cost, Decimal::from(21));
    }

    #[test]
    fn zero_usage_costs_nothing() {
        let pricing = ModelPricing {
            input_cost_per_million: Decimal::from(3),
            output_cost_per_million: Decimal::from(15),
            cache_read_cost_per_million: Decimal::ZERO,
            cache_creation_cost_per_million: Decimal::ZERO,
        };
        let cost = CostCalculator::calculate(&TokenUsage::default(), &pricing, Decimal::ONE);
        assert_eq!(cost.total_cost, Decimal::ZERO);
        let _ = ApiType::Claude;
    }
}

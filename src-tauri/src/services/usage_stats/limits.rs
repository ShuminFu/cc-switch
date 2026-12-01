//! Provider spend limits (REF-07).
//!
//! PERF-10: spend is summed over `created_at >= local midnight` (and the
//! month start) computed in Rust, so the queries can use indexes; FEAT-11
//! shares the same totals through the in-memory spend cache.

use super::*;

impl Database {
    /// 检查 Provider 使用限额
    pub fn check_provider_limits(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<ProviderLimitStatus, AppError> {
        let (limit_daily, limit_monthly) = self
            .get_provider_by_id(provider_id, app_type)
            .ok()
            .flatten()
            .map(|provider| provider_limits(&provider))
            .unwrap_or((None, None));

        let (daily_micros, monthly_micros) = self.provider_spend_micros(provider_id, app_type)?;
        let daily_usage = daily_micros as f64 / 1_000_000.0;
        let monthly_usage = monthly_micros as f64 / 1_000_000.0;

        let daily_exceeded = limit_daily
            .map(|limit| daily_usage >= limit)
            .unwrap_or(false);
        let monthly_exceeded = limit_monthly
            .map(|limit| monthly_usage >= limit)
            .unwrap_or(false);

        Ok(ProviderLimitStatus {
            provider_id: provider_id.to_string(),
            daily_usage: format!("{daily_usage:.6}"),
            daily_limit: limit_daily.map(|l| format!("{l:.2}")),
            daily_exceeded,
            monthly_usage: format!("{monthly_usage:.6}"),
            monthly_limit: limit_monthly.map(|l| format!("{l:.2}")),
            monthly_exceeded,
        })
    }
}

/// Provider 限额状态
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderLimitStatus {
    pub provider_id: String,
    pub daily_usage: String,
    pub daily_limit: Option<String>,
    pub daily_exceeded: bool,
    pub monthly_usage: String,
    pub monthly_limit: Option<String>,
    pub monthly_exceeded: bool,
}

//! `model_pricing` data access (DB-15): the per-row currency/modality
//! metadata and FX rates, and the exact/prefix lookup statements.
//! Model-name normalisation (which candidate ids to try) stays in
//! `services::usage_stats`; the pricing CRUD and the user override file
//! (`model-pricing.json`) are upstream's `services::model_pricing`.

use crate::database::Database;
use crate::error::AppError;
use rusqlite::{params, Connection, OptionalExtension};
use std::str::FromStr;

// The pricing table CRUD (list/update/delete, override file) is upstream's
// `services::model_pricing`; this DAO owns the catalog metadata and lookups.
impl Database {
    /// Set a pricing row's currency and declared input modalities
    /// (PRODUCT-40, PROV-33). The row becomes the user's (`source = 'user'`),
    /// and the capability snapshot used by the proxy is refreshed at once.
    pub fn set_model_pricing_metadata(
        &self,
        model_id: &str,
        currency: &str,
        input_modalities: Option<&[String]>,
    ) -> Result<(), AppError> {
        let currency = crate::database::model_catalog::normalize_currency(currency)?;
        let modalities = crate::database::model_catalog::modalities_to_json(input_modalities)?;
        let changed = self.write(|conn| {
            conn.execute(
                "UPDATE model_pricing SET currency = ?2, input_modalities = ?3, source = 'user'
                 WHERE model_id = ?1",
                params![model_id.trim(), currency, modalities],
            )
            .map_err(|e| AppError::Database(format!("更新模型定价元数据失败: {e}")))
        })?;
        if changed == 0 {
            return Err(AppError::localized(
                "usage.pricingNotFound",
                format!("模型定价不存在: {model_id}"),
                format!("Model pricing not found: {model_id}"),
            ));
        }
        self.refresh_model_catalog();
        Ok(())
    }

    /// Effective FX rates (units of each currency per 1 USD).
    pub fn get_pricing_fx_rates(
        &self,
    ) -> Result<std::collections::BTreeMap<String, String>, AppError> {
        self.read(|conn| {
            Ok(crate::database::model_catalog::load_fx_rates(conn)?
                .into_iter()
                .map(|(code, rate)| (code, rate.normalize().to_string()))
                .collect())
        })
    }

    /// Store user FX rates (units per 1 USD). Non-positive or unparsable
    /// rates are rejected; `USD` is always 1 and is not stored.
    pub fn set_pricing_fx_rates(
        &self,
        rates: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), AppError> {
        let mut stored = std::collections::BTreeMap::new();
        for (code, rate) in rates {
            let code = crate::database::model_catalog::normalize_currency(code)?;
            let parsed = rust_decimal::Decimal::from_str(rate.trim())
                .ok()
                .filter(|r| *r > rust_decimal::Decimal::ZERO);
            let Some(parsed) = parsed else {
                return Err(AppError::localized(
                    "usage.invalidFxRate",
                    format!("汇率无效: {code} = {rate}"),
                    format!("Invalid exchange rate: {code} = {rate}"),
                ));
            };
            if code != crate::database::model_catalog::BASE_CURRENCY {
                stored.insert(code, parsed.normalize().to_string());
            }
        }
        let json = serde_json::to_string(&stored).map_err(|e| AppError::Config(e.to_string()))?;
        self.set_setting(crate::database::model_catalog::FX_RATES_SETTING, &json)
    }
}

pub(crate) type PricingRowWithCurrency = (String, String, String, String, String);

/// PRODUCT-40: costs are USD. A row quoted in another currency is converted
/// with the configured FX rate; without a rate it is treated as unpriced
/// instead of being summed as dollars.
pub(crate) fn pricing_row_in_usd(
    conn: &Connection,
    (input, output, cache_read, cache_creation, currency): PricingRowWithCurrency,
) -> Result<Option<(String, String, String, String)>, AppError> {
    use crate::database::model_catalog::{load_fx_rates, price_to_usd, BASE_CURRENCY};
    if currency.trim().is_empty() || currency.eq_ignore_ascii_case(BASE_CURRENCY) {
        return Ok(Some((input, output, cache_read, cache_creation)));
    }
    let rates = load_fx_rates(conn)?;
    let convert = |price: &str| price_to_usd(price, currency.trim(), &rates);
    match (
        convert(&input),
        convert(&output),
        convert(&cache_read),
        convert(&cache_creation),
    ) {
        (Some(a), Some(b), Some(c), Some(d)) => Ok(Some((a, b, c, d))),
        _ => {
            log::warn!("模型定价货币 {currency} 没有可用汇率，按未定价处理");
            Ok(None)
        }
    }
}

pub(crate) fn query_model_pricing_exact(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<PricingRowWithCurrency>, AppError> {
    // PERF-31: the usage writer looks prices up for every logged request.
    conn.prepare_cached(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million, currency
         FROM model_pricing
         WHERE model_id = ?1",
    )
    .and_then(|mut stmt| {
        stmt.query_row([model_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .optional()
    })
    .map_err(|e| AppError::Database(format!("查询模型定价失败: {e}")))
}

pub(crate) fn query_model_pricing_prefix(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<PricingRowWithCurrency>, AppError> {
    let pattern = format!("{model_id}-%");
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million, currency
         FROM model_pricing
         WHERE model_id LIKE ?1
         ORDER BY LENGTH(model_id) ASC
         LIMIT 1",
        [pattern],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(format!("查询模型前缀定价失败: {e}")))
}

//! Display currency and FX rates (USE-F5).
//!
//! Stored usage costs are always USD and are never rewritten: conversion
//! happens only for display. Rates are "units of currency per 1 USD" and are
//! set by the user; an optional refresh pulls them from a pluggable
//! [`FxRateSource`] and leaves the saved rates untouched when it fails (e.g.
//! offline). Each provider can also declare the currency it bills in, so
//! balances reported in CNY can be shown next to USD spend.

use crate::database::Database;
use crate::error::AppError;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SETTINGS_KEY: &str = "usage_fx_config";
pub const BASE_CURRENCY: &str = "USD";
/// Currencies kept from a fetched rate table even before anyone uses them.
const COMMON_CURRENCIES: &[&str] = &["CNY", "EUR", "GBP", "HKD", "JPY", "KRW", "TWD"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FxConfig {
    /// ISO 4217 code costs are shown in (`USD` = no conversion)
    pub display_currency: String,
    /// Units of each currency per 1 USD, e.g. `{"CNY": 7.2}`
    #[serde(default)]
    pub rates: BTreeMap<String, f64>,
    /// Billing currency per provider, keyed `"<appType>:<providerId>"`
    #[serde(default)]
    pub provider_currencies: BTreeMap<String, String>,
    /// Where the rates came from: `manual` or a source name
    #[serde(default)]
    pub rate_source: Option<String>,
    /// Unix seconds of the last successful refresh or manual edit
    #[serde(default)]
    pub rates_updated_at: Option<i64>,
}

impl Default for FxConfig {
    fn default() -> Self {
        Self {
            display_currency: BASE_CURRENCY.to_string(),
            rates: BTreeMap::new(),
            provider_currencies: BTreeMap::new(),
            rate_source: None,
            rates_updated_at: None,
        }
    }
}

fn is_currency_code(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}

fn invalid(msg: String) -> AppError {
    AppError::InvalidInput(msg)
}

impl FxConfig {
    /// Uppercase codes, drop the USD self-rate, reject bad codes and rates.
    pub(crate) fn normalized(mut self) -> Result<Self, AppError> {
        self.display_currency = self.display_currency.trim().to_ascii_uppercase();
        if !is_currency_code(&self.display_currency) {
            return Err(invalid(format!(
                "invalid currency code: {}",
                self.display_currency
            )));
        }
        let mut rates = BTreeMap::new();
        for (code, rate) in self.rates {
            let code = code.trim().to_ascii_uppercase();
            if !is_currency_code(&code) {
                return Err(invalid(format!("invalid currency code: {code}")));
            }
            if !rate.is_finite() || rate <= 0.0 {
                return Err(invalid(format!("rate for {code} must be positive")));
            }
            if code != BASE_CURRENCY {
                rates.insert(code, rate);
            }
        }
        self.rates = rates;
        let mut providers = BTreeMap::new();
        for (key, code) in self.provider_currencies {
            let code = code.trim().to_ascii_uppercase();
            if key.trim().is_empty() {
                continue;
            }
            if !is_currency_code(&code) {
                return Err(invalid(format!("invalid currency code: {code}")));
            }
            providers.insert(key.trim().to_string(), code);
        }
        self.provider_currencies = providers;
        Ok(self)
    }

    /// Rate for `code` (units per USD); USD is always 1.
    pub fn rate(&self, code: &str) -> Option<f64> {
        if code.eq_ignore_ascii_case(BASE_CURRENCY) {
            return Some(1.0);
        }
        self.rates.get(&code.to_ascii_uppercase()).copied()
    }

    /// Convert `amount` from one currency to another through USD.
    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        let from_rate = self.rate(from)?;
        let to_rate = self.rate(to)?;
        Some(amount / from_rate * to_rate)
    }
}

/// A provider of USD-based exchange rates.
pub trait FxRateSource: Send + Sync {
    fn name(&self) -> &'static str;
    /// Units of each currency per 1 USD.
    fn fetch(&self) -> BoxFuture<'_, Result<BTreeMap<String, f64>, AppError>>;
}

/// Free, keyless rate table (`open.er-api.com`), refreshed daily upstream.
pub struct OpenErApiSource;

impl FxRateSource for OpenErApiSource {
    fn name(&self) -> &'static str {
        "open.er-api.com"
    }

    fn fetch(&self) -> BoxFuture<'_, Result<BTreeMap<String, f64>, AppError>> {
        Box::pin(async {
            let resp = crate::proxy::http_client::get()
                .get("https://open.er-api.com/v6/latest/USD")
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
                .map_err(|e| AppError::Message(format!("FX rate request failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(AppError::Message(format!(
                    "FX rate request failed: HTTP {}",
                    resp.status()
                )));
            }
            let body = resp
                .json::<serde_json::Value>()
                .await
                .map_err(|e| AppError::Message(format!("FX rate response unreadable: {e}")))?;
            parse_rate_table(&body)
        })
    }
}

/// `{"result":"success","rates":{"CNY":7.2,...}}` → rate map.
pub(crate) fn parse_rate_table(
    body: &serde_json::Value,
) -> Result<BTreeMap<String, f64>, AppError> {
    if body.get("result").and_then(|v| v.as_str()) == Some("error") {
        return Err(AppError::Message("FX rate source returned an error".into()));
    }
    let rates = body
        .get("rates")
        .and_then(|v| v.as_object())
        .ok_or_else(|| AppError::Message("FX rate response has no rates".into()))?;
    let out: BTreeMap<String, f64> = rates
        .iter()
        .filter_map(|(k, v)| Some((k.to_ascii_uppercase(), v.as_f64()?)))
        .filter(|(k, v)| is_currency_code(k) && v.is_finite() && *v > 0.0)
        .collect();
    if out.is_empty() {
        return Err(AppError::Message("FX rate response has no rates".into()));
    }
    Ok(out)
}

/// Merge fetched rates into `config`: keep currencies already in use plus a
/// few common ones; never touch anything when `fetched` is empty.
pub(crate) fn merge_fetched_rates(
    config: &FxConfig,
    fetched: &BTreeMap<String, f64>,
    source: &str,
    now: i64,
) -> FxConfig {
    let mut wanted: std::collections::BTreeSet<String> = config.rates.keys().cloned().collect();
    wanted.insert(config.display_currency.clone());
    wanted.extend(config.provider_currencies.values().cloned());
    wanted.extend(COMMON_CURRENCIES.iter().map(|c| c.to_string()));
    wanted.remove(BASE_CURRENCY);
    let mut next = config.clone();
    for code in wanted {
        if let Some(rate) = fetched.get(&code) {
            next.rates.insert(code, *rate);
        }
    }
    next.rate_source = Some(source.to_string());
    next.rates_updated_at = Some(now);
    next
}

impl Database {
    pub fn get_fx_config(&self) -> Result<FxConfig, AppError> {
        Ok(self
            .get_setting(SETTINGS_KEY)?
            .and_then(|raw| serde_json::from_str::<FxConfig>(&raw).ok())
            .unwrap_or_default())
    }

    pub fn save_fx_config(&self, config: FxConfig) -> Result<FxConfig, AppError> {
        let previous = self.get_fx_config()?;
        let mut config = config.normalized()?;
        // A manual rate edit marks the table as manual
        if config.rates != previous.rates {
            config.rate_source = Some("manual".to_string());
            config.rates_updated_at = Some(chrono::Utc::now().timestamp());
        }
        let raw =
            serde_json::to_string(&config).map_err(|e| AppError::JsonSerialize { source: e })?;
        self.set_setting(SETTINGS_KEY, &raw)?;
        Ok(config)
    }

    /// Refresh rates from `source`; on failure (e.g. offline) the saved
    /// config is left unchanged and the error is returned.
    pub async fn refresh_fx_rates(&self, source: &dyn FxRateSource) -> Result<FxConfig, AppError> {
        let fetched = source.fetch().await?;
        self.apply_fetched_fx_rates(&fetched, source.name())
    }

    pub fn apply_fetched_fx_rates(
        &self,
        fetched: &BTreeMap<String, f64>,
        source_name: &str,
    ) -> Result<FxConfig, AppError> {
        let current = self.get_fx_config()?;
        let next = merge_fetched_rates(
            &current,
            fetched,
            source_name,
            chrono::Utc::now().timestamp(),
        );
        let raw =
            serde_json::to_string(&next).map_err(|e| AppError::JsonSerialize { source: e })?;
        self.set_setting(SETTINGS_KEY, &raw)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(Result<BTreeMap<String, f64>, ()>);
    impl FxRateSource for Fixed {
        fn name(&self) -> &'static str {
            "fixed"
        }
        fn fetch(&self) -> BoxFuture<'_, Result<BTreeMap<String, f64>, AppError>> {
            let result = self
                .0
                .clone()
                .map_err(|_| AppError::Message("offline".into()));
            Box::pin(async move { result })
        }
    }

    fn cfg() -> FxConfig {
        FxConfig {
            display_currency: "cny".into(),
            rates: [("cny".to_string(), 7.2), ("USD".to_string(), 1.0)]
                .into_iter()
                .collect(),
            provider_currencies: [("claude:deepseek".to_string(), "cny".to_string())]
                .into_iter()
                .collect(),
            rate_source: None,
            rates_updated_at: None,
        }
    }

    #[test]
    fn conversion_goes_through_usd() {
        let c = cfg().normalized().unwrap();
        assert_eq!(c.display_currency, "CNY");
        assert!(!c.rates.contains_key("USD"));
        assert_eq!(c.convert(10.0, "USD", "CNY"), Some(72.0));
        assert_eq!(c.convert(72.0, "CNY", "USD"), Some(10.0));
        assert_eq!(c.convert(5.0, "USD", "USD"), Some(5.0));
        assert_eq!(c.convert(1.0, "USD", "EUR"), None, "unknown rate");
        assert_eq!(c.provider_currencies["claude:deepseek"], "CNY");
    }

    #[test]
    fn invalid_codes_and_rates_are_rejected() {
        let mut c = cfg();
        c.rates.insert("EUR".into(), 0.0);
        assert!(c.normalized().is_err());
        let mut c = cfg();
        c.display_currency = "dollars".into();
        assert!(c.normalized().is_err());
        let mut c = cfg();
        c.rates.insert("E1R".into(), 1.0);
        assert!(c.normalized().is_err());
        let mut c = cfg();
        c.rates.insert("JPY".into(), f64::NAN);
        assert!(c.normalized().is_err());
    }

    #[test]
    fn saving_never_touches_usage_costs_and_marks_manual_edits() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    total_cost_usd, latency_ms, status_code, created_at)
                 VALUES ('a', 'p', 'claude', 'm', '1.5', 1, 200, 1)",
                [],
            )
            .unwrap();
        }
        assert_eq!(db.get_fx_config().unwrap(), FxConfig::default());
        let saved = db.save_fx_config(cfg()).unwrap();
        assert_eq!(saved.rate_source.as_deref(), Some("manual"));
        assert_eq!(db.get_fx_config().unwrap(), saved);
        let conn = db.conn.lock().unwrap();
        let stored: String = conn
            .query_row(
                "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, "1.5");
    }

    #[tokio::test]
    async fn refresh_merges_wanted_rates_and_fails_gracefully_offline() {
        let db = Database::memory().unwrap();
        let saved = db.save_fx_config(cfg()).unwrap();

        // Offline: error, config unchanged
        assert!(db.refresh_fx_rates(&Fixed(Err(()))).await.is_err());
        assert_eq!(db.get_fx_config().unwrap(), saved);

        let fetched: BTreeMap<String, f64> = [
            ("CNY".to_string(), 7.1),
            ("EUR".to_string(), 0.9),
            ("XAU".to_string(), 0.0004),
        ]
        .into_iter()
        .collect();
        let next = db.refresh_fx_rates(&Fixed(Ok(fetched))).await.unwrap();
        assert_eq!(next.rates["CNY"], 7.1);
        assert_eq!(next.rates["EUR"], 0.9, "common currencies are kept");
        assert!(
            !next.rates.contains_key("XAU"),
            "unused exotic codes are not"
        );
        assert_eq!(next.rate_source.as_deref(), Some("fixed"));
        assert!(next.rates_updated_at.is_some());
    }

    #[test]
    fn rate_table_parsing() {
        let body = serde_json::json!({
            "result": "success",
            "rates": {"USD": 1, "CNY": 7.25, "bad": 3, "ZZZ": -1}
        });
        let rates = parse_rate_table(&body).unwrap();
        assert_eq!(rates.get("CNY"), Some(&7.25));
        assert!(!rates.contains_key("ZZZ"));
        assert!(parse_rate_table(&serde_json::json!({"result": "error"})).is_err());
        assert!(parse_rate_table(&serde_json::json!({})).is_err());
    }
}

//! What-if repricing and model comparison (USE-F4).
//!
//! "The tokens in this range would cost $Y on model B." Tokens are summed per
//! model (detail rows and rollups, fresh-input normalised), then priced at the
//! `model_pricing` list rates of each candidate. Comparisons use list prices
//! on both sides — provider cost multipliers are left out so models compare
//! like for like — and base rates only: long-context premiums depend on each
//! request's size, which aggregates no longer carry.

use super::{detail_clause, param_refs, rollup_clause, UsageScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::proxy::usage::calculator::ModelPricing;
use crate::services::sql_helpers::fresh_input_sql;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Upper bound on candidate models per request (keeps the UI and query cheap).
const MAX_TARGET_MODELS: usize = 12;

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WhatIfRequest {
    pub scope: UsageScope,
    /// Model ids (as in the pricing table) to price the same tokens on.
    pub target_models: Vec<String>,
}

/// Token totals in the scope (fresh-input semantics).
#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TokenTotals {
    pub fresh_input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_creation: u64,
    /// Share of `cache_creation` written with a 1-hour TTL
    pub cache_creation_1h: u64,
}

impl TokenTotals {
    fn add(&mut self, o: &TokenTotals) {
        self.fresh_input += o.fresh_input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_creation += o.cache_creation;
        self.cache_creation_1h += o.cache_creation_1h;
    }
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WhatIfScenario {
    pub model: String,
    /// False when the model has no price: `cost_usd` is then empty.
    pub priced: bool,
    pub cost_usd: Option<String>,
    /// `cost_usd - current_list_cost_usd`
    pub delta_usd: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WhatIfReport {
    /// Stored cost (with multipliers), as on the dashboard
    pub actual_cost_usd: String,
    /// The same tokens at each source model's list price
    pub current_list_cost_usd: String,
    /// Tokens of models without a price (excluded from the list-price figures)
    pub unpriced_tokens: u64,
    pub tokens: TokenTotals,
    /// What cache reads saved versus paying the input rate for them
    pub cache_savings_usd: String,
    pub scenarios: Vec<WhatIfScenario>,
}

/// List-price cost (USD) of `t` on `p`, base rates.
pub(crate) fn price_tokens(t: &TokenTotals, p: &ModelPricing) -> Decimal {
    let rates = p.effective_rates(0);
    let million = Decimal::from(1_000_000);
    let cache_creation =
        ModelPricing::cache_creation_cost(&rates, t.cache_creation, t.cache_creation_1h);
    (Decimal::from(t.fresh_input) * rates.input
        + Decimal::from(t.output) * rates.output
        + Decimal::from(t.cache_read) * rates.cache_read)
        / million
        + cache_creation
}

/// Saving from cache hits on `p`: cache reads billed at the cache rate
/// instead of the input rate.
pub(crate) fn cache_savings(t: &TokenTotals, p: &ModelPricing) -> Decimal {
    let rates = p.effective_rates(0);
    let diff = rates.input - rates.cache_read;
    if diff <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    Decimal::from(t.cache_read) * diff / Decimal::from(1_000_000)
}

fn usd(d: Decimal) -> String {
    format!("{:.6}", d.round_dp(6))
}

/// Token totals per effective model plus the stored cost (nanos) in scope.
fn tokens_by_model(
    conn: &rusqlite::Connection,
    scope: &UsageScope,
) -> Result<(BTreeMap<String, TokenTotals>, i64), AppError> {
    let mut out: BTreeMap<String, TokenTotals> = BTreeMap::new();
    let mut nanos: i64 = 0;
    let model_l = super::super::effective_model_sql("l");
    let model_r = super::super::effective_model_sql("r");
    let d = detail_clause(scope, false);
    let r = rollup_clause(scope)?;
    let queries = [
        (
            format!(
                "SELECT {model_l}, SUM({fresh}), SUM(l.output_tokens), SUM(l.cache_read_tokens),
                        SUM(l.cache_creation_tokens), SUM(COALESCE(l.cache_creation_1h_tokens, 0)),
                        COALESCE(SUM(l.total_cost_nanos), 0)
                 FROM proxy_request_logs l {} {} GROUP BY 1",
                d.join,
                d.where_clause,
                fresh = fresh_input_sql("l"),
            ),
            &d.params,
        ),
        (
            format!(
                "SELECT {model_r}, SUM({fresh}), SUM(r.output_tokens), SUM(r.cache_read_tokens),
                        SUM(r.cache_creation_tokens), 0, COALESCE(SUM(r.total_cost_nanos), 0)
                 FROM usage_daily_rollups r {} {} GROUP BY 1",
                r.join,
                r.where_clause,
                fresh = fresh_input_sql("r"),
            ),
            &r.params,
        ),
    ];
    for (sql, params) in queries {
        let mut stmt = conn.prepare(&sql)?;
        let refs = param_refs(params);
        let rows = stmt.query_map(refs.as_slice(), |row| {
            let n = |i: usize| -> rusqlite::Result<u64> {
                Ok(row.get::<_, Option<i64>>(i)?.unwrap_or(0).max(0) as u64)
            };
            Ok((
                row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                TokenTotals {
                    fresh_input: n(1)?,
                    output: n(2)?,
                    cache_read: n(3)?,
                    cache_creation: n(4)?,
                    cache_creation_1h: n(5)?,
                },
                row.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows {
            let (model, totals, cost) = row?;
            out.entry(model).or_default().add(&totals);
            nanos += cost;
        }
    }
    Ok((out, nanos))
}

/// Pure part of the report, given per-model tokens and a price lookup.
pub(crate) fn build_report(
    by_model: &BTreeMap<String, TokenTotals>,
    actual_nanos: i64,
    targets: &[String],
    lookup: impl Fn(&str) -> Option<ModelPricing>,
) -> WhatIfReport {
    let mut tokens = TokenTotals::default();
    let mut current = Decimal::ZERO;
    let mut savings = Decimal::ZERO;
    let mut unpriced_tokens = 0_u64;
    for (model, t) in by_model {
        tokens.add(t);
        match lookup(model) {
            Some(p) => {
                current += price_tokens(t, &p);
                savings += cache_savings(t, &p);
            }
            None => {
                unpriced_tokens += t.fresh_input + t.output + t.cache_read + t.cache_creation;
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let scenarios = targets
        .iter()
        .map(|m| m.trim())
        .filter(|m| !m.is_empty() && seen.insert(m.to_string()))
        .take(MAX_TARGET_MODELS)
        .map(|model| match lookup(model) {
            Some(p) => {
                let cost = price_tokens(&tokens, &p);
                WhatIfScenario {
                    model: model.to_string(),
                    priced: true,
                    cost_usd: Some(usd(cost)),
                    delta_usd: Some(usd(cost - current)),
                }
            }
            None => WhatIfScenario {
                model: model.to_string(),
                priced: false,
                cost_usd: None,
                delta_usd: None,
            },
        })
        .collect();
    WhatIfReport {
        actual_cost_usd: usd(Decimal::from(actual_nanos) / Decimal::from(1_000_000_000)),
        current_list_cost_usd: usd(current),
        unpriced_tokens,
        tokens,
        cache_savings_usd: usd(savings),
        scenarios,
    }
}

impl Database {
    pub fn get_whatif_repricing(&self, request: &WhatIfRequest) -> Result<WhatIfReport, AppError> {
        let conn = lock_conn!(self.conn);
        let (by_model, nanos) = tokens_by_model(&conn, &request.scope)?;
        // Resolve each model's price once
        let prices: BTreeMap<&str, Option<ModelPricing>> = by_model
            .keys()
            .chain(request.target_models.iter())
            .map(|m| (m.trim(), super::super::find_model_pricing(&conn, m.trim())))
            .collect();
        Ok(build_report(
            &by_model,
            nanos,
            &request.target_models,
            |m| prices.get(m).cloned().flatten(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn pricing(input: &str, output: &str, cache_read: &str, cache_write: &str) -> ModelPricing {
        ModelPricing::from_strings(input, output, cache_read, cache_write).unwrap()
    }

    fn sample() -> BTreeMap<String, TokenTotals> {
        let mut m = BTreeMap::new();
        m.insert(
            "big".to_string(),
            TokenTotals {
                fresh_input: 1_000_000,
                output: 100_000,
                cache_read: 2_000_000,
                cache_creation: 500_000,
                cache_creation_1h: 0,
            },
        );
        m.insert(
            "mystery".to_string(),
            TokenTotals {
                fresh_input: 10,
                output: 5,
                ..Default::default()
            },
        );
        m
    }

    fn lookup(m: &str) -> Option<ModelPricing> {
        match m {
            "big" => Some(pricing("3", "15", "0.3", "3.75")),
            "small" => Some(pricing("1", "5", "0.1", "1.25")),
            _ => None,
        }
    }

    #[test]
    fn prices_tokens_at_list_rates() {
        let t = &sample()["big"];
        // 1M×3 + 0.1M×15 + 2M×0.3 + 0.5M×3.75 = 3 + 1.5 + 0.6 + 1.875
        assert_eq!(
            price_tokens(t, &lookup("big").unwrap()),
            Decimal::from_str("6.975").unwrap()
        );
        // Cache reads saved (3 - 0.3) × 2M
        assert_eq!(
            cache_savings(t, &lookup("big").unwrap()),
            Decimal::from_str("5.4").unwrap()
        );
    }

    #[test]
    fn one_hour_cache_writes_use_their_own_rate() {
        let mut p = pricing("3", "15", "0.3", "3.75");
        p.cache_creation_1h_cost_per_million = Some(Decimal::from(6));
        let t = TokenTotals {
            cache_creation: 1_000_000,
            cache_creation_1h: 400_000,
            ..Default::default()
        };
        // 0.6M × 3.75 + 0.4M × 6
        assert_eq!(price_tokens(&t, &p), Decimal::from_str("4.65").unwrap());
    }

    #[test]
    fn report_compares_targets_against_current_list_price() {
        let report = build_report(
            &sample(),
            8_000_000_000,
            &["small".into(), "small".into(), "nope".into(), " ".into()],
            lookup,
        );
        assert_eq!(report.actual_cost_usd, "8.000000");
        assert_eq!(report.current_list_cost_usd, "6.975000");
        assert_eq!(report.unpriced_tokens, 15);
        assert_eq!(report.cache_savings_usd, "5.400000");
        assert_eq!(report.tokens.fresh_input, 1_000_010);
        assert_eq!(report.scenarios.len(), 2, "duplicates and blanks dropped");
        let small = &report.scenarios[0];
        // All tokens (incl. the unpriced model's) on "small":
        // 1.00001M×1 + 0.100005M×5 + 2M×0.1 + 0.5M×1.25
        assert_eq!(small.cost_usd.as_deref(), Some("2.325035"));
        assert_eq!(small.delta_usd.as_deref(), Some("-4.649965"));
        assert!(!report.scenarios[1].priced);
        assert_eq!(report.scenarios[1].cost_usd, None);
    }

    #[test]
    fn database_report_sums_detail_and_rollups_per_model() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "DELETE FROM model_pricing;
                 INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                    output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million)
                 VALUES ('alpha', 'Alpha', '2', '8', '0.2', '2.5'),
                        ('beta', 'Beta', '1', '4', '0.1', '1.25');",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, cache_read_tokens, total_cost_usd,
                    latency_ms, status_code, created_at, input_token_semantics)
                 VALUES ('a', 'p', 'claude', 'alpha', 1000000, 0, 1000000, '2.2', 1, 200, ?1, 2)",
                [chrono::Utc::now().timestamp()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model,
                    request_count, success_count, output_tokens, total_cost_usd, input_token_semantics)
                 VALUES ('2020-01-01', 'claude', 'p', 'alpha', 1, 1, 1000000, '8', 2)",
                [],
            )
            .unwrap();
        }
        let report = db
            .get_whatif_repricing(&WhatIfRequest {
                scope: UsageScope::default(),
                target_models: vec!["beta".into()],
            })
            .unwrap();
        assert_eq!(report.actual_cost_usd, "10.200000");
        // alpha list: 1M×2 + 1M×0.2 + 1M×8
        assert_eq!(report.current_list_cost_usd, "10.200000");
        assert_eq!(report.scenarios[0].cost_usd.as_deref(), Some("5.100000"));
        assert_eq!(report.cache_savings_usd, "1.800000");
    }
}

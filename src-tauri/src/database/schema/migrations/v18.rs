//! Schema 迁移 v17 -> v18：不改结构，只重算 CCS-044 之前被成本回填多计的
//! Grok Build 用量成本（CCS-221）。

use crate::database::Database;
use crate::error::AppError;
use crate::proxy::usage::calculator::{CostBreakdown, CostCalculator, ModelPricing};
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_FRESH;
use crate::services::usage_stats::{find_model_pricing, stored_usage_pricing_models};
use rusqlite::{params, Connection, OptionalExtension};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;

const GROKBUILD: &str = "grokbuild";

const LOG_COLUMNS: &[&str] = &[
    "app_type",
    "provider_id",
    "model",
    "request_model",
    "pricing_model",
    "cost_multiplier",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "input_token_semantics",
    "input_cost_usd",
    "output_cost_usd",
    "cache_read_cost_usd",
    "cache_creation_cost_usd",
    "total_cost_usd",
];

const ROLLUP_COLUMNS: &[&str] = &[
    "app_type",
    "provider_id",
    "model",
    "request_model",
    "pricing_model",
    "request_count",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_creation_tokens",
    "input_token_semantics",
    "total_cost_usd",
];

impl Database {
    /// v17 -> v18 (CCS-221): until CCS-044 the cost backfill billed the whole
    /// `input_tokens` of a Grok Build row at the input price, but for Grok Build
    /// that count includes the cached tokens, which are billed again at the
    /// cache prices. Live pricing was always right, so only usage whose stored
    /// cost is exactly what the old backfill produced is re-priced; running
    /// this again finds nothing to change.
    pub(in crate::database::schema) fn migrate_v17_to_v18(
        conn: &Connection,
    ) -> Result<(), AppError> {
        let has_logs = Self::table_has_columns(conn, "proxy_request_logs", LOG_COLUMNS)?;
        let logs = if has_logs {
            reprice_grokbuild_logs(conn)?
        } else {
            0
        };
        let rollups = if Self::table_has_columns(conn, "usage_daily_rollups", ROLLUP_COLUMNS)? {
            let sources = MultiplierSources {
                logs: has_logs,
                providers: Self::table_has_columns(conn, "providers", &["id", "app_type", "meta"])?,
                proxy_config: Self::table_has_columns(
                    conn,
                    "proxy_config",
                    &["app_type", "default_cost_multiplier"],
                )?,
            };
            reprice_grokbuild_rollups(conn, &sources)?
        } else {
            0
        };
        if logs + rollups > 0 {
            log::info!(
                "已重算 {logs} 条 Grok Build 请求日志与 {rollups} 条日汇总的成本（CCS-221）"
            );
        }
        Ok(())
    }

    fn table_has_columns(
        conn: &Connection,
        table: &str,
        columns: &[&str],
    ) -> Result<bool, AppError> {
        if !Self::table_exists(conn, table)? {
            return Ok(false);
        }
        for column in columns {
            if !Self::has_column(conn, table, column)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(format!("重算 Grok Build 用量成本失败: {e}"))
}

/// Prices by model ID, each looked up once.
type PricingCache = HashMap<String, Option<ModelPricing>>;

/// The price the cost backfill uses for a stored row (same lookup order).
fn stored_row_pricing(
    conn: &Connection,
    cache: &mut PricingCache,
    model: &str,
    request_model: Option<&str>,
    pricing_model: Option<&str>,
) -> Option<ModelPricing> {
    stored_usage_pricing_models(model, request_model, pricing_model)
        .into_iter()
        .find_map(|model| {
            cache
                .entry(model.to_string())
                .or_insert_with(|| find_model_pricing(conn, model))
                .clone()
        })
}

/// Cost of Grok Build usage with `billed_input` tokens billed at the input
/// price. The old backfill billed all of `input_tokens`; the corrected rule
/// bills the fresh part only.
fn grokbuild_cost(
    billed_input: u64,
    output: u64,
    cache_read: u64,
    cache_creation: u64,
    pricing: &ModelPricing,
    multiplier: Decimal,
) -> CostBreakdown {
    CostCalculator::calculate_for_stored_usage(
        GROKBUILD,
        INPUT_TOKEN_SEMANTICS_FRESH,
        billed_input,
        output,
        cache_read,
        cache_creation,
        pricing,
        multiplier,
    )
}

/// The value the backfill stored for `amount` (six decimals).
fn stored_amount(amount: Decimal) -> String {
    format!("{amount:.6}")
}

fn same_amount(stored: &str, amount: Decimal) -> bool {
    match (
        Decimal::from_str(stored.trim()),
        Decimal::from_str(&stored_amount(amount)),
    ) {
        (Ok(stored), Ok(expected)) => stored == expected,
        _ => false,
    }
}

fn tokens(value: i64) -> Option<u64> {
    u64::try_from(value).ok()
}

/// Detail rows: the row's own multiplier and per-part costs are stored, so a
/// row is re-priced only when its input and total cost are exactly the old
/// backfill result for the current price. Rows priced live, rows whose price
/// changed since, and rows already re-priced do not match.
fn reprice_grokbuild_logs(conn: &Connection) -> Result<usize, AppError> {
    struct Row {
        rowid: i64,
        model: String,
        request_model: Option<String>,
        pricing_model: Option<String>,
        multiplier: String,
        tokens: [i64; 4],
        semantics: i64,
        input_cost: String,
        total_cost: String,
    }

    let rows = {
        let mut stmt = conn
            .prepare(
                "SELECT rowid, model, request_model, pricing_model,
                        CAST(cost_multiplier AS TEXT),
                        CAST(input_tokens AS INTEGER), CAST(output_tokens AS INTEGER),
                        CAST(cache_read_tokens AS INTEGER),
                        CAST(cache_creation_tokens AS INTEGER),
                        CAST(input_token_semantics AS INTEGER),
                        CAST(input_cost_usd AS TEXT), CAST(total_cost_usd AS TEXT)
                 FROM proxy_request_logs
                 WHERE app_type = ?1
                   AND input_token_semantics != ?2
                   AND (cache_read_tokens > 0 OR cache_creation_tokens > 0)
                   AND CAST(total_cost_usd AS REAL) > 0",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![GROKBUILD, INPUT_TOKEN_SEMANTICS_FRESH], |row| {
                Ok(Row {
                    rowid: row.get(0)?,
                    model: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    request_model: row.get(2)?,
                    pricing_model: row.get(3)?,
                    multiplier: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    tokens: [row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?],
                    semantics: row.get(9)?,
                    input_cost: row.get::<_, Option<String>>(10)?.unwrap_or_default(),
                    total_cost: row.get::<_, Option<String>>(11)?.unwrap_or_default(),
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?
    };

    let mut pricing_cache = PricingCache::new();
    let mut repriced = 0;
    for row in rows {
        let Some(pricing) = stored_row_pricing(
            conn,
            &mut pricing_cache,
            &row.model,
            row.request_model.as_deref(),
            row.pricing_model.as_deref(),
        ) else {
            continue;
        };
        let [Some(input), Some(output), Some(cache_read), Some(cache_creation)] =
            row.tokens.map(tokens)
        else {
            continue;
        };
        // 与回填相同：倍率解析失败按 1 计
        let multiplier = Decimal::from_str(&row.multiplier).unwrap_or(Decimal::ONE);
        let old = grokbuild_cost(
            input,
            output,
            cache_read,
            cache_creation,
            &pricing,
            multiplier,
        );
        let new = CostCalculator::calculate_for_stored_usage(
            GROKBUILD,
            row.semantics,
            input,
            output,
            cache_read,
            cache_creation,
            &pricing,
            multiplier,
        );
        if !same_amount(&row.input_cost, old.input_cost)
            || !same_amount(&row.total_cost, old.total_cost)
            || same_amount(&stored_amount(old.total_cost), new.total_cost)
        {
            continue;
        }
        conn.execute(
            "UPDATE proxy_request_logs
             SET input_cost_usd = ?1, output_cost_usd = ?2, cache_read_cost_usd = ?3,
                 cache_creation_cost_usd = ?4, total_cost_usd = ?5
             WHERE rowid = ?6",
            params![
                stored_amount(new.input_cost),
                stored_amount(new.output_cost),
                stored_amount(new.cache_read_cost),
                stored_amount(new.cache_creation_cost),
                stored_amount(new.total_cost),
                row.rowid
            ],
        )
        .map_err(db_err)?;
        repriced += 1;
    }
    Ok(repriced)
}

/// Where the multipliers a rollup may have been priced with can be read.
struct MultiplierSources {
    logs: bool,
    providers: bool,
    proxy_config: bool,
}

/// Multipliers the provider's Grok Build usage may have been priced with: 1,
/// those stored on its remaining request logs, its own and the app default.
fn known_multipliers(
    conn: &Connection,
    provider_id: &str,
    sources: &MultiplierSources,
) -> Result<Vec<Decimal>, AppError> {
    let mut raw = vec!["1".to_string()];
    if sources.logs {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT CAST(cost_multiplier AS TEXT) FROM proxy_request_logs
                 WHERE app_type = ?1 AND provider_id = ?2",
            )
            .map_err(db_err)?;
        let values = stmt
            .query_map(params![GROKBUILD, provider_id], |row| {
                row.get::<_, Option<String>>(0)
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        raw.extend(values.into_iter().flatten());
    }
    if sources.providers {
        let meta: Option<Option<String>> = conn
            .query_row(
                "SELECT CAST(meta AS TEXT) FROM providers WHERE id = ?1 AND app_type = ?2",
                params![provider_id, GROKBUILD],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let provider_multiplier = meta
            .flatten()
            .and_then(|meta| serde_json::from_str::<serde_json::Value>(&meta).ok())
            .and_then(|meta| meta.get("costMultiplier")?.as_str().map(str::to_string));
        raw.extend(provider_multiplier);
    }
    if sources.proxy_config {
        let default: Option<Option<String>> = conn
            .query_row(
                "SELECT CAST(default_cost_multiplier AS TEXT) FROM proxy_config
                 WHERE app_type = ?1",
                [GROKBUILD],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        raw.extend(default.flatten());
    }
    let mut multipliers: Vec<Decimal> = raw
        .iter()
        .filter_map(|value| Decimal::from_str(value.trim()).ok())
        .filter(|multiplier| *multiplier > Decimal::ZERO)
        .collect();
    multipliers.sort();
    multipliers.dedup();
    Ok(multipliers)
}

/// Daily rollups keep only the total and the fresh input. A rollup is
/// re-priced when its total is the old backfill result for all of its
/// requests at exactly one of the provider's known multipliers, and the
/// corrected total at none of them. Rollups that mix live-priced and
/// backfilled requests match neither, and a total that fits at several
/// multipliers cannot tell which one was billed: both are left as they are.
fn reprice_grokbuild_rollups(
    conn: &Connection,
    sources: &MultiplierSources,
) -> Result<usize, AppError> {
    struct Rollup {
        rowid: i64,
        provider_id: String,
        model: String,
        request_model: String,
        pricing_model: String,
        request_count: i64,
        tokens: [i64; 4],
        total_cost: Option<f64>,
    }

    let rollups = {
        let mut stmt = conn
            .prepare(
                "SELECT rowid, provider_id, model, request_model, pricing_model,
                        CAST(request_count AS INTEGER),
                        CAST(input_tokens AS INTEGER), CAST(output_tokens AS INTEGER),
                        CAST(cache_read_tokens AS INTEGER),
                        CAST(cache_creation_tokens AS INTEGER),
                        CAST(total_cost_usd AS REAL)
                 FROM usage_daily_rollups
                 WHERE app_type = ?1
                   AND input_token_semantics = ?2
                   AND (cache_read_tokens > 0 OR cache_creation_tokens > 0)
                   AND CAST(total_cost_usd AS REAL) > 0",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![GROKBUILD, INPUT_TOKEN_SEMANTICS_FRESH], |row| {
                Ok(Rollup {
                    rowid: row.get(0)?,
                    provider_id: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    model: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    request_model: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    pricing_model: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    request_count: row.get(5)?,
                    tokens: [row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?],
                    total_cost: row.get(10)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?
    };

    let mut pricing_cache = PricingCache::new();
    let mut multipliers_by_provider: HashMap<String, Vec<Decimal>> = HashMap::new();
    let mut repriced = 0;
    for rollup in rollups {
        // Rollups store a missing request/pricing model as ''
        let Some(pricing) = stored_row_pricing(
            conn,
            &mut pricing_cache,
            &rollup.model,
            Some(rollup.request_model.as_str()).filter(|model| !model.is_empty()),
            Some(rollup.pricing_model.as_str()).filter(|model| !model.is_empty()),
        ) else {
            continue;
        };
        let [Some(fresh_input), Some(output), Some(cache_read), Some(cache_creation)] =
            rollup.tokens.map(tokens)
        else {
            continue;
        };
        let Some(stored) = rollup.total_cost else {
            continue;
        };
        // 明细行成本各自保留 6 位小数后再累加，容差按请求数放宽；
        // 另加相对容差，吸收大额总计在浮点比较中的误差
        let tolerance = rollup.request_count.max(1) as f64 * 1e-6 + stored.abs() * 1e-9;
        let matches = |amount: Decimal| {
            amount
                .to_f64()
                .is_some_and(|amount| (amount - stored).abs() <= tolerance)
        };
        let old_input = fresh_input
            .saturating_add(cache_read)
            .saturating_add(cache_creation);
        let old = grokbuild_cost(
            old_input,
            output,
            cache_read,
            cache_creation,
            &pricing,
            Decimal::ONE,
        );
        let new = grokbuild_cost(
            fresh_input,
            output,
            cache_read,
            cache_creation,
            &pricing,
            Decimal::ONE,
        );

        let multipliers = match multipliers_by_provider.get(&rollup.provider_id) {
            Some(multipliers) => multipliers,
            None => {
                let multipliers = known_multipliers(conn, &rollup.provider_id, sources)?;
                multipliers_by_provider
                    .entry(rollup.provider_id.clone())
                    .or_insert(multipliers)
            }
        };
        if multipliers
            .iter()
            .any(|multiplier| matches(new.total_cost * multiplier))
        {
            continue;
        }
        let mut fitting = multipliers
            .iter()
            .filter(|multiplier| matches(old.total_cost * **multiplier));
        let (Some(multiplier), None) = (fitting.next(), fitting.next()) else {
            continue;
        };
        conn.execute(
            "UPDATE usage_daily_rollups SET total_cost_usd = ?1 WHERE rowid = ?2",
            params![stored_amount(new.total_cost * multiplier), rollup.rowid],
        )
        .map_err(db_err)?;
        repriced += 1;
    }
    Ok(repriced)
}

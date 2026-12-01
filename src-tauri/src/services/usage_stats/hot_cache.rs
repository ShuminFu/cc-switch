//! In-memory caches the proxy consults on every request (PERF-10, FEAT-11):
//!
//! - the model price table, reloaded only after `model_pricing` changes;
//! - each limited provider's spend today and this month, loaded once from
//!   the database and then kept current from the usage-log funnel
//!   ([`Database::record_usage_log`]).

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// A spend entry is re-read from the database at most this often, so usage
/// written outside the proxy (session-log sync, deletes) is picked up.
pub(crate) const SPEND_RELOAD_INTERVAL: Duration = Duration::from_secs(60);

pub(crate) type PricingRow = (String, String, String, String);

/// The whole `model_pricing` table (a few hundred rows).
#[derive(Debug, Default)]
pub(crate) struct PriceTable {
    exact: HashMap<String, PricingRow>,
    /// `(lowercased id, id)`, shortest first (SQLite `LIKE` is ASCII
    /// case-insensitive and the SQL lookup orders by `LENGTH`).
    by_length: Vec<(String, String)>,
}

impl PriceTable {
    pub(crate) fn load(conn: &Connection) -> Result<Self, AppError> {
        let mut stmt = conn
            .prepare(
                "SELECT model_id, input_cost_per_million, output_cost_per_million,
                        cache_read_cost_per_million, cache_creation_cost_per_million
                 FROM model_pricing",
            )
            .map_err(|e| AppError::Database(crate::tr!("usage.queryPricingFailed", e)))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    (
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ),
                ))
            })
            .map_err(|e| AppError::Database(crate::tr!("usage.queryPricingFailed", e)))?;
        let mut table = PriceTable::default();
        for row in rows {
            let (id, prices) =
                row.map_err(|e| AppError::Database(crate::tr!("usage.queryPricingFailed", e)))?;
            table.by_length.push((id.to_ascii_lowercase(), id.clone()));
            table.exact.insert(id, prices);
        }
        table
            .by_length
            .sort_by(|a, b| (a.1.chars().count(), &a.1).cmp(&(b.1.chars().count(), &b.1)));
        Ok(table)
    }

    fn exact(&self, model_id: &str) -> Option<PricingRow> {
        self.exact.get(model_id).cloned()
    }

    /// Same result as `model_id LIKE '{candidate}-%'` (escaped) ordered by length.
    fn prefix(&self, candidate: &str) -> Option<PricingRow> {
        let prefix = format!("{}-", candidate.to_ascii_lowercase());
        self.by_length
            .iter()
            .find(|(lower, _)| lower.starts_with(&prefix))
            .and_then(|(_, id)| self.exact(id))
    }

    /// Pricing row for a model id, with the same candidate rules as
    /// [`find_model_pricing_row`].
    pub(crate) fn lookup(&self, model_id: &str) -> Option<PricingRow> {
        find_pricing_with(
            model_id,
            |c| Ok(self.exact(c)),
            |c| Ok::<_, AppError>(self.prefix(c)),
        )
        .ok()
        .flatten()
    }
}

#[derive(Debug, Clone, Copy)]
struct SpendEntry {
    day: NaiveDate,
    daily_micros: i64,
    monthly_micros: i64,
    loaded_at: Instant,
}

/// Process-wide hot caches owned by a [`Database`].
#[derive(Default)]
pub(crate) struct HotCaches {
    /// Bumped by the update hook whenever `model_pricing` changes.
    pub(crate) pricing_generation: AtomicU64,
    prices: RwLock<Option<(u64, Arc<PriceTable>)>>,
    spend: Mutex<HashMap<(String, String), SpendEntry>>,
    /// Test hook: database loads of the price table.
    pub(crate) price_loads: AtomicU64,
}

impl HotCaches {
    pub(crate) fn invalidate_all(&self) {
        self.pricing_generation.fetch_add(1, Ordering::Release);
        self.lock_spend().0.clear();
    }

    pub(crate) fn lock_spend(&self) -> SpendGuard<'_> {
        SpendGuard(self.spend.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

/// The spend map, locked. [`Database::record_usage_log`] holds it while it
/// adds a row's cost and queues the row, and a reload holds it across the
/// flush and the query, so a row is counted exactly once.
pub(crate) struct SpendGuard<'a>(std::sync::MutexGuard<'a, HashMap<(String, String), SpendEntry>>);

impl SpendGuard<'_> {
    /// Add a logged request's cost to a cached spend entry (if any).
    pub(crate) fn add(&mut self, app_type: &str, provider_id: &str, micros: i64) {
        if micros == 0 {
            return;
        }
        if let Some(entry) = self
            .0
            .get_mut(&(app_type.to_string(), provider_id.to_string()))
        {
            entry.daily_micros = entry.daily_micros.saturating_add(micros);
            entry.monthly_micros = entry.monthly_micros.saturating_add(micros);
        }
    }
}

/// Local-time boundaries used by spend queries, computed in Rust so SQL can
/// compare raw `created_at` / `date` columns (PERF-10: index-friendly).
#[derive(Debug, Clone)]
pub(crate) struct SpendWindow {
    pub today: NaiveDate,
    pub day_start: i64,
    pub day_end: i64,
    pub month_start: i64,
    pub month_end: i64,
    pub today_str: String,
    pub month_first_str: String,
    pub next_month_first_str: String,
}

fn local_midnight_ts(date: NaiveDate) -> i64 {
    let naive = date.and_hms_opt(0, 0, 0).unwrap_or_default();
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.timestamp())
        // A DST gap at midnight: fall back to UTC interpretation (±1 h).
        .unwrap_or_else(|| naive.and_utc().timestamp())
}

impl SpendWindow {
    pub(crate) fn for_day(today: NaiveDate) -> Self {
        use chrono::Datelike;
        let tomorrow = today.succ_opt().unwrap_or(today);
        let month_first = today.with_day(1).unwrap_or(today);
        let next_month_first = if month_first.month() == 12 {
            NaiveDate::from_ymd_opt(month_first.year() + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(month_first.year(), month_first.month() + 1, 1)
        }
        .unwrap_or(tomorrow);
        Self {
            today,
            day_start: local_midnight_ts(today),
            day_end: local_midnight_ts(tomorrow),
            month_start: local_midnight_ts(month_first),
            month_end: local_midnight_ts(next_month_first),
            today_str: today.format("%Y-%m-%d").to_string(),
            month_first_str: month_first.format("%Y-%m-%d").to_string(),
            next_month_first_str: next_month_first.format("%Y-%m-%d").to_string(),
        }
    }

    pub(crate) fn now() -> Self {
        Self::for_day(Local::now().date_naive())
    }
}

/// SQL for one provider's spend in `[start, end)`: detail logs by
/// `created_at`, rollups by `date` (PERF-10).
pub(crate) const SPEND_SQL: &str = "SELECT
        (SELECT COALESCE(SUM(total_cost_micros), 0) FROM proxy_request_logs
          WHERE provider_id = ?1 AND app_type = ?2
            AND created_at >= ?3 AND created_at < ?4)
      + (SELECT COALESCE(SUM(total_cost_micros), 0) FROM usage_daily_rollups
          WHERE provider_id = ?1 AND app_type = ?2
            AND date >= ?5 AND date < ?6)";

/// Today's and this month's spend for one provider, in micro-USD.
pub(crate) fn query_provider_spend_micros(
    conn: &Connection,
    provider_id: &str,
    app_type: &str,
    window: &SpendWindow,
) -> Result<(i64, i64), AppError> {
    let tomorrow_str = window
        .today
        .succ_opt()
        .unwrap_or(window.today)
        .format("%Y-%m-%d")
        .to_string();
    let query = |start: i64, end: i64, from: &str, to: &str| -> Result<i64, AppError> {
        conn.query_row(
            SPEND_SQL,
            params![provider_id, app_type, start, end, from, to],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| AppError::Database(e.to_string()))
    };
    let daily = query(
        window.day_start,
        window.day_end,
        &window.today_str,
        &tomorrow_str,
    )?;
    let monthly = query(
        window.month_start,
        window.month_end,
        &window.month_first_str,
        &window.next_month_first_str,
    )?;
    Ok((daily, monthly))
}

/// Spend limits configured on a provider's meta, in USD.
pub(crate) fn provider_limits(provider: &crate::provider::Provider) -> (Option<f64>, Option<f64>) {
    let parse = |v: &Option<String>| {
        v.as_deref()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|l| l.is_finite() && *l >= 0.0)
    };
    match &provider.meta {
        Some(meta) => (parse(&meta.limit_daily_usd), parse(&meta.limit_monthly_usd)),
        None => (None, None),
    }
}

/// FEAT-11: which spend limit a provider has reached, if any.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum LimitReached {
    Daily { spent: f64, limit: f64 },
    Monthly { spent: f64, limit: f64 },
}

impl Database {
    fn price_table(&self) -> Result<Arc<PriceTable>, AppError> {
        let generation = self.hot.pricing_generation.load(Ordering::Acquire);
        if let Some((cached_gen, table)) = self.hot.prices.read().ok().and_then(|c| c.clone()) {
            if cached_gen == generation {
                return Ok(table);
            }
        }
        let table = Arc::new(PriceTable::load(&*self.read_conn()?)?);
        self.hot.price_loads.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut cache) = self.hot.prices.write() {
            *cache = Some((generation, table.clone()));
        }
        Ok(table)
    }

    /// PERF-10: pricing row for a model from the in-memory price table.
    pub(crate) fn cached_model_pricing_row(
        &self,
        model_id: &str,
    ) -> Result<Option<PricingRow>, AppError> {
        Ok(self.price_table()?.lookup(model_id))
    }

    /// Today's and this month's spend (micro-USD) for a provider, from the
    /// cache when fresh. Blocking: may read the database.
    pub(crate) fn provider_spend_micros(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<(i64, i64), AppError> {
        let window = SpendWindow::now();
        let key = (app_type.to_string(), provider_id.to_string());
        // Held across the reload so no usage row is queued (and added) between
        // the flush and the query: the cached total is exact.
        let mut spend = self.hot.lock_spend();
        if let Some(entry) = spend.0.get(&key) {
            if entry.day == window.today && entry.loaded_at.elapsed() < SPEND_RELOAD_INTERVAL {
                return Ok((entry.daily_micros, entry.monthly_micros));
            }
        }
        self.flush_usage_logs();
        let (daily_micros, monthly_micros) =
            query_provider_spend_micros(&*self.read_conn()?, provider_id, app_type, &window)?;
        spend.0.insert(
            key,
            SpendEntry {
                day: window.today,
                daily_micros,
                monthly_micros,
                loaded_at: Instant::now(),
            },
        );
        Ok((daily_micros, monthly_micros))
    }

    /// FEAT-11: the limit a provider has reached, or `None` (also when it has
    /// no limits, without touching the database).
    pub(crate) fn provider_limit_reached(
        &self,
        provider: &crate::provider::Provider,
        app_type: &str,
    ) -> Result<Option<LimitReached>, AppError> {
        let (daily_limit, monthly_limit) = provider_limits(provider);
        if daily_limit.is_none() && monthly_limit.is_none() {
            return Ok(None);
        }
        let (daily, monthly) = self.provider_spend_micros(&provider.id, app_type)?;
        let (daily, monthly) = (daily as f64 / 1_000_000.0, monthly as f64 / 1_000_000.0);
        if let Some(limit) = daily_limit.filter(|l| daily >= *l) {
            return Ok(Some(LimitReached::Daily {
                spent: daily,
                limit,
            }));
        }
        if let Some(limit) = monthly_limit.filter(|l| monthly >= *l) {
            return Ok(Some(LimitReached::Monthly {
                spent: monthly,
                limit,
            }));
        }
        Ok(None)
    }
}

#[cfg(test)]
pub(crate) mod tests;

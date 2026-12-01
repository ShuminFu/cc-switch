//! Usage insights of phase 3 (M3):
//!
//! * [`Database::get_latency_report`] (OB-04): p50 / p95 of the total
//!   latency (`latency_ms`, the request's duration) and of the time to first
//!   token (`first_token_ms`) per provider and per model, plus a sparkline of
//!   the median latency over the range. Successful proxied requests only
//!   (response-cache hits and failures would distort the figures).
//! * [`Database::get_cache_savings`] (OB-05): money saved by prompt caching
//!   (cache reads priced at the input rate minus the cache-read rate) and by
//!   the response cache (`saved_cost_usd` of `cache_hit` rows, v29).
//! * [`Database::get_unpriced_usage`] (OB-06): requests stored at cost 0 with
//!   tokens because their model has no price, grouped by model.
//!
//! Percentiles use the nearest-rank method on the exact values.

use super::latency_cache;
use super::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

/// Points of the latency sparkline.
pub const SPARK_BUCKETS: usize = 12;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencyStats {
    /// Provider id (provider rows) or model id (model rows).
    pub key: String,
    /// Provider name or model id.
    pub label: String,
    /// App of a provider row; `None` for model rows.
    pub app_type: Option<String>,
    #[cfg_attr(test, ts(type = "number"))]
    pub request_count: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub p50_latency_ms: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub p95_latency_ms: u64,
    /// Requests with a time to first token (streaming).
    #[cfg_attr(test, ts(type = "number"))]
    pub first_token_count: u64,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub p50_first_token_ms: Option<u64>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub p95_first_token_ms: Option<u64>,
    /// Median latency per time bucket ([`SPARK_BUCKETS`]), `None` = no data.
    #[cfg_attr(test, ts(type = "Array<number | null>"))]
    pub sparkline: Vec<Option<u64>>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencyReport {
    pub providers: Vec<LatencyStats>,
    pub models: Vec<LatencyStats>,
}

/// Nearest-rank percentile of sorted values (`p` in 1..=100).
#[cfg(test)]
pub fn percentile(sorted: &[u32], p: u32) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (u64::from(p) * sorted.len() as u64).div_ceil(100).max(1);
    sorted.get(rank as usize - 1).map(|v| u64::from(*v))
}

#[derive(Default)]
struct LatencyAcc {
    key: String,
    app_type: Option<String>,
    latency: Vec<u32>,
    first_token: Vec<u32>,
    buckets: Vec<Vec<u32>>,
}

impl LatencyAcc {
    fn new(key: &str, app_type: Option<&str>) -> Self {
        Self {
            key: key.to_string(),
            app_type: app_type.map(str::to_string),
            buckets: vec![Vec::new(); SPARK_BUCKETS],
            ..Self::default()
        }
    }

    fn add(&mut self, latency: u32, first_token: Option<u32>, bucket: usize) {
        self.latency.push(latency);
        if let Some(t) = first_token {
            self.first_token.push(t);
        }
        self.buckets[bucket].push(latency);
    }

    fn finish(mut self, label: String) -> LatencyStats {
        let (p50, p95) = select_percentiles(&mut self.latency);
        let (t50, t95) = select_percentiles(&mut self.first_token);
        let sparkline = self
            .buckets
            .iter_mut()
            .map(|b| select_percentiles(b).0)
            .collect();
        LatencyStats {
            key: self.key,
            label,
            app_type: self.app_type,
            request_count: self.latency.len() as u64,
            p50_latency_ms: p50.unwrap_or(0),
            p95_latency_ms: p95.unwrap_or(0),
            first_token_count: self.first_token.len() as u64,
            p50_first_token_ms: t50,
            p95_first_token_ms: t95,
            sparkline,
        }
    }
}

/// Nearest-rank p50 and p95 of unsorted values in O(n); same results as
/// `percentile` on the sorted values. Small inputs use selection; larger
/// ones (QA-07) a counting pass over the top 16 significant bits, then
/// selection inside the one bucket that holds each rank (latencies below
/// 65 s are counted exactly in the first pass).
pub fn select_percentiles(values: &mut [u32]) -> (Option<u64>, Option<u64>) {
    let n = values.len() as u64;
    if n == 0 {
        return (None, None);
    }
    let rank = |p: u64| ((p * n).div_ceil(100).max(1) - 1) as usize;
    let (k50, k95) = (rank(50), rank(95));
    if values.len() < COUNTING_MIN_LEN {
        let (left, p95, _) = values.select_nth_unstable(k95);
        let p95 = u64::from(*p95);
        let p50 = if k50 == k95 {
            p95
        } else {
            u64::from(*left.select_nth_unstable(k50).1)
        };
        return (Some(p50), Some(p95));
    }
    let max = values.iter().copied().max().unwrap_or(0);
    let shift = (32 - max.leading_zeros()).saturating_sub(16);
    let mut counts = vec![0u32; (max >> shift) as usize + 1];
    for &v in values.iter() {
        counts[(v >> shift) as usize] += 1;
    }
    // Bucket and rank inside it of both targets, in one cumulative pass.
    let mut targets = [(k50, 0usize, 0usize), (k95, 0, 0)];
    let mut seen = 0usize;
    let mut next = 0;
    for (bucket, &count) in counts.iter().enumerate() {
        let count = count as usize;
        while next < targets.len() && targets[next].0 < seen + count {
            targets[next].1 = bucket;
            targets[next].2 = targets[next].0 - seen;
            next += 1;
        }
        if next == targets.len() {
            break;
        }
        seen += count;
    }
    let value_at = |(_, bucket, within): (usize, usize, usize)| -> u64 {
        if shift == 0 {
            return bucket as u64;
        }
        let mut inside: Vec<u32> = values
            .iter()
            .copied()
            .filter(|v| (v >> shift) as usize == bucket)
            .collect();
        u64::from(*inside.select_nth_unstable(within).1)
    };
    (Some(value_at(targets[0])), Some(value_at(targets[1])))
}

/// Below this many values plain selection is cheaper than counting.
const COUNTING_MIN_LEN: usize = 4096;

/// Groups keyed by string without allocating for known keys.
struct Groups {
    index: HashMap<String, usize>,
    items: Vec<LatencyAcc>,
}

impl Groups {
    fn new() -> Self {
        Self {
            index: HashMap::new(),
            items: Vec::new(),
        }
    }

    fn index(&mut self, key: &str, app_type: Option<&str>) -> usize {
        match self.index.get(key) {
            Some(i) => *i,
            None => {
                self.items.push(LatencyAcc::new(
                    key.split('\u{1f}').next().unwrap_or(key),
                    app_type,
                ));
                self.index.insert(key.to_string(), self.items.len() - 1);
                self.items.len() - 1
            }
        }
    }
}

fn provider_names(conn: &Connection) -> HashMap<(String, String), String> {
    let mut out = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id, app_type, name FROM providers") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for (id, app, name) in rows.flatten() {
                out.insert((id, app), name);
            }
        }
    }
    out
}

/// Range filter shared by the insight queries: `(conditions, params)`.
fn range_filter(
    alias: &str,
    start: Option<i64>,
    end: Option<i64>,
    app_type: Option<&str>,
) -> (Vec<String>, Vec<Box<dyn rusqlite::ToSql>>) {
    let mut conds = Vec::new();
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    if let Some(s) = start {
        conds.push(format!("{alias}.created_at >= ?"));
        params.push(Box::new(s));
    }
    if let Some(e) = end {
        conds.push(format!("{alias}.created_at <= ?"));
        params.push(Box::new(e));
    }
    if let Some(app) = app_type {
        conds.push(format!(
            "{} = ?",
            folded_app_type_sql(&format!("{alias}.app_type"))
        ));
        params.push(Box::new(app.to_string()));
    }
    (conds, params)
}

fn price_decimal(s: &str) -> Decimal {
    Decimal::from_str(s.trim()).unwrap_or(Decimal::ZERO)
}

impl Database {
    /// OB-04: latency percentiles per provider and per model in
    /// `[start, end]` (unix seconds, inclusive), optionally for one app.
    pub fn get_latency_report(
        &self,
        start: Option<i64>,
        end: Option<i64>,
        app_type: Option<&str>,
    ) -> Result<LatencyReport, AppError> {
        let conn = lock_conn!(self.conn);
        latency_report_on_conn(&conn, start, end, app_type)
    }

    /// OB-04 / QA-07: fill `latency_day_cache` for every closed UTC day that
    /// has eligible log rows, a week at a time (the connection is released
    /// between chunks), so the first latency report after start-up or after
    /// the v35 migration does not pay for filling it. Days already cached
    /// are skipped. Returns the number of days covered.
    pub fn warm_latency_day_cache(&self) -> Result<i64, AppError> {
        const CHUNK_DAYS: i64 = 7;
        let first_ts = {
            let conn = lock_conn!(self.conn);
            if !latency_cache::table_exists(&conn) {
                return Ok(0);
            }
            let sql = format!(
                "SELECT MIN(l.created_at) FROM proxy_request_logs l WHERE {}",
                latency_eligible_conds().join(" AND ")
            );
            conn.query_row(&sql, [], |r| r.get::<_, Option<i64>>(0))?
        };
        let Some(first_ts) = first_ts else {
            return Ok(0);
        };
        let today = latency_cache::day_of(chrono::Utc::now().timestamp());
        let first_day = latency_cache::day_of(first_ts);
        let last_day = today - 1;
        if last_day < first_day {
            return Ok(0);
        }
        let eligible = latency_eligible_conds().join(" AND ");
        let model = effective_model_sql("l");
        let mut day = first_day;
        while day <= last_day {
            let end = (day + CHUNK_DAYS - 1).min(last_day);
            let conn = lock_conn!(self.conn);
            latency_cache::ensure_filled(&conn, day, end, &eligible, &model)?;
            drop(conn);
            day = end + 1;
        }
        Ok(last_day - first_day + 1)
    }

    /// OB-05: prompt-cache and response-cache savings per provider and model.
    pub fn get_cache_savings(
        &self,
        start: Option<i64>,
        end: Option<i64>,
        app_type: Option<&str>,
    ) -> Result<CacheSavingsReport, AppError> {
        let conn = lock_conn!(self.conn);
        cache_savings_on_conn(&conn, start, end, app_type)
    }

    /// OB-06: usage stored at cost 0 because its model has no price.
    pub fn get_unpriced_usage(
        &self,
        start: Option<i64>,
        end: Option<i64>,
        app_type: Option<&str>,
    ) -> Result<UnpricedUsage, AppError> {
        let conn = lock_conn!(self.conn);
        unpriced_usage_on_conn(&conn, start, end, app_type)
    }
}

/// Rows the latency report reads (alias `l`): successful proxied requests
/// with a latency, response-cache hits excluded. The unary `+` keeps
/// SQLite on the `created_at` index: with the status index it would walk
/// every successful row of the table for a range of a few hours (QA-07).
fn latency_eligible_conds() -> Vec<String> {
    vec![
        "COALESCE(l.data_source, 'proxy') = 'proxy'".into(),
        "+l.status_code >= 200 AND +l.status_code < 300".into(),
        "+l.latency_ms > 0".into(),
        "COALESCE(l.request_tag, '') <> 'cache_hit'".into(),
    ]
}

/// Provider and model groups of the report.
struct LatencyGroups {
    providers: Groups,
    models: Groups,
    key: String,
}

impl LatencyGroups {
    fn new() -> Self {
        Self {
            providers: Groups::new(),
            models: Groups::new(),
            key: String::new(),
        }
    }

    /// `(provider index, model index)` of a row's keys.
    fn indices(&mut self, provider: &str, app: &str, model: &str) -> (usize, usize) {
        let mut key = std::mem::take(&mut self.key);
        key.clear();
        key.push_str(provider);
        key.push('\u{1f}');
        key.push_str(app);
        let p = self.providers.index(&key, Some(app));
        self.key = key;
        (p, self.models.index(model, None))
    }

    fn add(
        &mut self,
        (p, m): (usize, usize),
        latency: u32,
        first_token: Option<u32>,
        bucket: usize,
    ) {
        self.providers.items[p].add(latency, first_token, bucket);
        self.models.items[m].add(latency, first_token, bucket);
    }
}

/// Feed the log rows of `[lo, hi]` (inclusive, open ends allowed).
fn scan_log_rows(
    conn: &Connection,
    groups: &mut LatencyGroups,
    (lo, hi): (Option<i64>, Option<i64>),
    app_type: Option<&str>,
    bucket_of: &dyn Fn(i64) -> usize,
) -> Result<(), AppError> {
    let (mut conds, params) = range_filter("l", lo, hi, app_type);
    conds.extend(latency_eligible_conds());
    let sql = format!(
        "SELECT l.provider_id, l.app_type, {}, l.latency_ms, l.first_token_ms, l.created_at
           FROM proxy_request_logs l WHERE {}",
        effective_model_sql("l"),
        conds.join(" AND ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let mut rows = stmt.query(refs.as_slice())?;
    while let Some(row) = rows.next()? {
        let idx = groups.indices(
            row.get_ref(0)?.as_str().unwrap_or_default(),
            row.get_ref(1)?.as_str().unwrap_or_default(),
            row.get_ref(2)?.as_str().unwrap_or_default(),
        );
        let latency = row.get::<_, i64>(3)?.clamp(0, i64::from(u32::MAX)) as u32;
        let first_token = row
            .get::<_, Option<i64>>(4)?
            .filter(|t| *t > 0)
            .map(|t| t.min(i64::from(u32::MAX)) as u32);
        groups.add(idx, latency, first_token, bucket_of(row.get::<_, i64>(5)?));
    }
    Ok(())
}

/// QA-07: the closed whole days `[first, last]` from `latency_day_cache`
/// (filled on first use, ADR-0025).
fn read_cached_days(
    conn: &Connection,
    groups: &mut LatencyGroups,
    (first, last): (i64, i64),
    app_type: Option<&str>,
    bucket_of: &dyn Fn(i64) -> usize,
) -> Result<(), AppError> {
    let eligible = latency_eligible_conds().join(" AND ");
    latency_cache::ensure_filled(conn, first, last, &eligible, &effective_model_sql("l"))?;
    let folded = folded_app_type_sql("c.app_type");
    latency_cache::for_each_group(
        conn,
        first,
        last,
        app_type.map(|app| (folded.as_str(), app)),
        |day, provider, app, model, data| {
            let idx = groups.indices(provider, app, model);
            let day_start = day * latency_cache::DAY_SECS;
            for e in latency_cache::decode(data) {
                let first_token = (e.first_token > 0).then_some(e.first_token);
                let bucket = bucket_of(day_start + i64::from(e.offset));
                groups.add(idx, e.latency, first_token, bucket);
            }
        },
    )
}

pub(crate) fn latency_report_on_conn(
    conn: &Connection,
    start: Option<i64>,
    end: Option<i64>,
    app_type: Option<&str>,
) -> Result<LatencyReport, AppError> {
    // Bucket bounds: the requested range, or the data's own span.
    let (lo, hi) = match (start, end) {
        (Some(s), Some(e)) if e > s => (s, e),
        _ => {
            let (mut conds, params) = range_filter("l", start, end, app_type);
            conds.extend(latency_eligible_conds());
            let span_sql = format!(
                "SELECT MIN(l.created_at), MAX(l.created_at) FROM proxy_request_logs l WHERE {}",
                conds.join(" AND ")
            );
            let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            conn.query_row(&span_sql, refs.as_slice(), |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                ))
            })?
        }
    };
    let width = (hi - lo).max(0) + 1;
    let bucket_of = |ts: i64| -> usize {
        let offset = (ts - lo).max(0);
        // i64 arithmetic unless the range is absurdly wide (i128 is slow
        // per row, QA-07).
        let i = match offset.checked_mul(SPARK_BUCKETS as i64) {
            Some(scaled) => (scaled / width) as usize,
            None => (offset as i128 * SPARK_BUCKETS as i128 / width as i128) as usize,
        };
        i.min(SPARK_BUCKETS - 1)
    };

    // QA-07: whole closed UTC days inside the range come from the day
    // cache, the partial days at the edges from the log. With an open end
    // the data's span stands in for it (no rows exist beyond it).
    let mut groups = LatencyGroups::new();
    let today = latency_cache::day_of(chrono::Utc::now().timestamp());
    let days = latency_cache::full_days(start.unwrap_or(lo), end.unwrap_or(hi), today)
        .filter(|_| latency_cache::table_exists(conn));
    let mut cached = None;
    if let Some(days) = days {
        match read_cached_days(conn, &mut groups, days, app_type, &bucket_of) {
            Ok(()) => cached = Some(days),
            Err(e) => {
                log::warn!("latency day cache unavailable, reading the log: {e}");
                groups = LatencyGroups::new();
            }
        }
    }
    match cached {
        Some((first, last)) => {
            let day = latency_cache::DAY_SECS;
            scan_log_rows(
                conn,
                &mut groups,
                (start, Some(first * day - 1)),
                app_type,
                &bucket_of,
            )?;
            scan_log_rows(
                conn,
                &mut groups,
                (Some((last + 1) * day), end),
                app_type,
                &bucket_of,
            )?;
        }
        None => scan_log_rows(conn, &mut groups, (start, end), app_type, &bucket_of)?,
    }
    let LatencyGroups {
        providers, models, ..
    } = groups;

    let names = provider_names(conn);
    let mut report = LatencyReport {
        providers: providers
            .items
            .into_iter()
            .map(|acc| {
                let app = acc.app_type.clone().unwrap_or_default();
                let label = names
                    .get(&(acc.key.clone(), app))
                    .cloned()
                    .unwrap_or_else(|| acc.key.clone());
                acc.finish(label)
            })
            .collect(),
        models: models
            .items
            .into_iter()
            .map(|acc| {
                let label = acc.key.clone();
                acc.finish(label)
            })
            .collect(),
    };
    for list in [&mut report.providers, &mut report.models] {
        list.sort_by(|a, b| {
            b.request_count
                .cmp(&a.request_count)
                .then(a.label.cmp(&b.label))
        });
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// OB-05
// ---------------------------------------------------------------------------

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheSavings {
    pub provider_id: String,
    pub provider_name: String,
    pub app_type: String,
    pub model: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub cache_read_tokens: u64,
    /// Cache reads × (input price − cache-read price) × multiplier.
    pub prompt_cache_saved_usd: f64,
    #[cfg_attr(test, ts(type = "number"))]
    pub response_cache_hits: u64,
    /// Cost the response cache avoided.
    pub response_cache_saved_usd: f64,
    pub total_saved_usd: f64,
    /// Whether the model has a price (prompt-cache savings need one).
    pub priced: bool,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheSavingsReport {
    pub rows: Vec<CacheSavings>,
    pub prompt_cache_saved_usd: f64,
    pub response_cache_saved_usd: f64,
    pub total_saved_usd: f64,
}

/// Saving of `cache_read` tokens at `pricing` (input − cache read), USD.
pub fn prompt_cache_saving(
    cache_read: u64,
    input_per_mtok: Decimal,
    cache_read_per_mtok: Decimal,
    multiplier: Decimal,
) -> Decimal {
    let diff = (input_per_mtok - cache_read_per_mtok).max(Decimal::ZERO);
    Decimal::from(cache_read) * diff / Decimal::from(1_000_000u64) * multiplier
}

pub(crate) fn cache_savings_on_conn(
    conn: &Connection,
    start: Option<i64>,
    end: Option<i64>,
    app_type: Option<&str>,
) -> Result<CacheSavingsReport, AppError> {
    let (mut detail, mut params) = range_filter("l", start, end, app_type);
    detail.push(effective_usage_log_filter("l"));
    detail
        .push("(l.cache_read_tokens > 0 OR COALESCE(l.request_tag, '') = 'cache_hit')".to_string());
    let mut rollup = Vec::new();
    let bounds = compute_rollup_date_bounds(start, end)?;
    let mut rollup_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    push_rollup_date_filters(&mut rollup, &mut rollup_params, "r.date", &bounds);
    if let Some(app) = app_type {
        rollup.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
        rollup_params.push(Box::new(app.to_string()));
    }
    rollup.push("r.cache_read_tokens > 0".to_string());
    let sql = format!(
        "SELECT provider_id, app_type, model, multiplier,
                SUM(cache_read), SUM(hits), SUM(saved)
           FROM (
             SELECT l.provider_id, l.app_type, {} AS model,
                    COALESCE(l.cost_multiplier, '1') AS multiplier,
                    l.cache_read_tokens AS cache_read,
                    CASE WHEN COALESCE(l.request_tag, '') = 'cache_hit' THEN 1 ELSE 0 END AS hits,
                    CASE WHEN COALESCE(l.request_tag, '') = 'cache_hit'
                         THEN COALESCE(CAST(l.saved_cost_usd AS REAL), 0) ELSE 0 END AS saved
               FROM proxy_request_logs l WHERE {}
             UNION ALL
             SELECT r.provider_id, r.app_type, {} AS model, '1', r.cache_read_tokens, 0, 0
               FROM usage_daily_rollups r WHERE {}
           )
          GROUP BY provider_id, app_type, model, multiplier",
        effective_model_sql("l"),
        detail.join(" AND "),
        effective_model_sql("r"),
        if rollup.is_empty() {
            "1".to_string()
        } else {
            rollup.join(" AND ")
        }
    );
    params.extend(rollup_params);
    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let raw: Vec<(String, String, String, String, i64, i64, f64)> = {
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
            ))
        })?;
        rows.collect::<Result<_, _>>()?
    };

    let names = provider_names(conn);
    let mut prices: HashMap<String, Option<(Decimal, Decimal)>> = HashMap::new();
    let mut grouped: Vec<CacheSavings> = Vec::new();
    let mut index: HashMap<(String, String, String), usize> = HashMap::new();
    for (provider, app, model, multiplier, cache_read, hits, saved) in raw {
        let price = prices
            .entry(model.clone())
            .or_insert_with(|| {
                find_model_pricing_row(conn, &model)
                    .ok()
                    .flatten()
                    .map(|(input, _, read, _)| (price_decimal(&input), price_decimal(&read)))
            })
            .to_owned();
        let multiplier = Decimal::from_str(multiplier.trim()).unwrap_or(Decimal::ONE);
        let prompt = price
            .map(|(input, read)| {
                prompt_cache_saving(cache_read.max(0) as u64, input, read, multiplier)
            })
            .and_then(|d| d.to_f64())
            .unwrap_or(0.0);
        let key = (provider.clone(), app.clone(), model.clone());
        let i = *index.entry(key).or_insert_with(|| {
            grouped.push(CacheSavings {
                provider_name: names
                    .get(&(provider.clone(), app.clone()))
                    .cloned()
                    .unwrap_or_else(|| provider.clone()),
                provider_id: provider,
                app_type: app,
                model,
                cache_read_tokens: 0,
                prompt_cache_saved_usd: 0.0,
                response_cache_hits: 0,
                response_cache_saved_usd: 0.0,
                total_saved_usd: 0.0,
                priced: price.is_some(),
            });
            grouped.len() - 1
        });
        let row = &mut grouped[i];
        row.cache_read_tokens += cache_read.max(0) as u64;
        row.prompt_cache_saved_usd += prompt;
        row.response_cache_hits += hits.max(0) as u64;
        row.response_cache_saved_usd += saved;
        row.total_saved_usd = row.prompt_cache_saved_usd + row.response_cache_saved_usd;
    }
    grouped.sort_by(|a, b| b.total_saved_usd.total_cmp(&a.total_saved_usd));
    let prompt: f64 = grouped.iter().map(|r| r.prompt_cache_saved_usd).sum();
    let response: f64 = grouped.iter().map(|r| r.response_cache_saved_usd).sum();
    Ok(CacheSavingsReport {
        rows: grouped,
        prompt_cache_saved_usd: prompt,
        response_cache_saved_usd: response,
        total_saved_usd: prompt + response,
    })
}

// ---------------------------------------------------------------------------
// OB-06
// ---------------------------------------------------------------------------

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpricedModel {
    /// The model id to add a price for.
    pub model: String,
    pub app_type: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub request_count: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub total_tokens: u64,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpricedUsage {
    #[cfg_attr(test, ts(type = "number"))]
    pub request_count: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub total_tokens: u64,
    pub models: Vec<UnpricedModel>,
}

pub(crate) fn unpriced_usage_on_conn(
    conn: &Connection,
    start: Option<i64>,
    end: Option<i64>,
    app_type: Option<&str>,
) -> Result<UnpricedUsage, AppError> {
    let (mut conds, params) = range_filter("l", start, end, app_type);
    conds.push(effective_usage_log_filter("l"));
    conds.push("CAST(l.total_cost_usd AS REAL) <= 0".into());
    conds.push(
        "(l.input_tokens > 0 OR l.output_tokens > 0 OR l.cache_read_tokens > 0 \
          OR l.cache_creation_tokens > 0)"
            .into(),
    );
    conds.push("COALESCE(l.request_tag, '') <> 'cache_hit'".into());
    conds.push("CAST(COALESCE(l.cost_multiplier, '1') AS REAL) <> 0".into());
    let sql = format!(
        "SELECT {} AS app, l.model, COALESCE(l.request_model, ''), COALESCE(l.pricing_model, ''),
                COUNT(*),
                SUM({} + l.output_tokens + l.cache_read_tokens + l.cache_creation_tokens)
           FROM proxy_request_logs l WHERE {}
          GROUP BY app, l.model, l.request_model, l.pricing_model",
        folded_app_type_sql("l.app_type"),
        fresh_input_sql("l"),
        conds.join(" AND ")
    );
    let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let raw: Vec<(String, String, String, String, i64, i64)> = {
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get::<_, Option<i64>>(5)?.unwrap_or(0),
            ))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let mut out = UnpricedUsage::default();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    let mut priced: HashMap<String, bool> = HashMap::new();
    for (app, model, request_model, pricing_model, count, tokens) in raw {
        // The model the row is priced by (see `get_log_model_pricing_cached`).
        let name = [
            pricing_model.as_str(),
            model.as_str(),
            request_model.as_str(),
        ]
        .into_iter()
        .find(|m| !is_placeholder_pricing_model(m))
        .map(str::to_string);
        let Some(name) = name else { continue };
        let has_price = *priced
            .entry(name.clone())
            .or_insert_with(|| find_model_pricing_row(conn, &name).ok().flatten().is_some());
        if has_price {
            // Priced (possibly free, or waiting for the next backfill).
            continue;
        }
        let (count, tokens) = (count.max(0) as u64, tokens.max(0) as u64);
        out.request_count += count;
        out.total_tokens += tokens;
        let i = *index.entry((app.clone(), name.clone())).or_insert_with(|| {
            out.models.push(UnpricedModel {
                model: name,
                app_type: app,
                request_count: 0,
                total_tokens: 0,
            });
            out.models.len() - 1
        });
        out.models[i].request_count += count;
        out.models[i].total_tokens += tokens;
    }
    out.models.sort_by(|a, b| {
        b.total_tokens
            .cmp(&a.total_tokens)
            .then(a.model.cmp(&b.model))
    });
    Ok(out)
}

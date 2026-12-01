//! QA-07: per-day cache of the latency report's input (ADR-0025).
//!
//! Exact percentiles need every value in the range; reading 1M wide log
//! rows took ~590 ms. For every closed UTC day the eligible rows are kept
//! here packed per provider / app / model (12 bytes a row: latency, time to
//! first token, seconds into the day), so a report reads a few blobs per
//! day instead of the log rows, and scans the log only for the partial days
//! at the edges of the range (today, and the edges of a range that does not
//! start or end on a UTC day boundary).
//!
//! Days are filled on first use. Triggers on `proxy_request_logs` (v35)
//! delete a day's entries whenever one of its rows is inserted, deleted or
//! updated in a column the report reads, so a later report refills it from
//! the log: results are the same as reading the log directly.

use rusqlite::{params, Connection};

use crate::error::AppError;

pub const DAY_SECS: i64 = 86_400;
const ENTRY_BYTES: usize = 12;

/// UTC day number of a unix timestamp (same rounding as SQLite's `/`).
pub fn day_of(ts: i64) -> i64 {
    ts / DAY_SECS
}

/// The closed days (before `today`) that lie entirely in `[lo, hi]`.
pub fn full_days(lo: i64, hi: i64, today: i64) -> Option<(i64, i64)> {
    if lo < 0 || hi < lo {
        return None;
    }
    let first = (lo + DAY_SECS - 1) / DAY_SECS;
    let last = ((hi + 1) / DAY_SECS - 1).min(today - 1);
    (first <= last).then_some((first, last))
}

/// One cached row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub latency: u32,
    /// 0 = no first token recorded.
    pub first_token: u32,
    /// Seconds since the start of the day.
    pub offset: u32,
}

pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * ENTRY_BYTES);
    for e in entries {
        out.extend_from_slice(&e.latency.to_le_bytes());
        out.extend_from_slice(&e.first_token.to_le_bytes());
        out.extend_from_slice(&e.offset.to_le_bytes());
    }
    out
}

pub fn decode(data: &[u8]) -> impl Iterator<Item = Entry> + '_ {
    data.chunks_exact(ENTRY_BYTES).map(|c| Entry {
        latency: u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
        first_token: u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
        offset: u32::from_le_bytes([c[8], c[9], c[10], c[11]]),
    })
}

pub fn table_exists(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'latency_day_cache'",
        [],
        |_| Ok(()),
    )
    .is_ok()
}

/// Fill the days of `[first, last]` that are not cached yet. `eligible` is
/// the report's row filter on alias `l` (without range or app), `model_sql`
/// its model expression.
pub fn ensure_filled(
    conn: &Connection,
    first: i64,
    last: i64,
    eligible: &str,
    model_sql: &str,
) -> Result<(), AppError> {
    let mut cached = std::collections::HashSet::new();
    {
        let mut stmt = conn.prepare(
            "SELECT day FROM latency_day_cache WHERE day BETWEEN ?1 AND ?2 AND row_count = 0",
        )?;
        let rows = stmt.query_map(params![first, last], |r| r.get::<_, i64>(0))?;
        for day in rows {
            cached.insert(day?);
        }
    }
    // Contiguous runs of missing days, each filled with one range scan.
    let mut runs: Vec<(i64, i64)> = Vec::new();
    for day in first..=last {
        if cached.contains(&day) {
            continue;
        }
        match runs.last_mut() {
            Some((_, end)) if *end + 1 == day => *end = day,
            _ => runs.push((day, day)),
        }
    }
    if runs.is_empty() {
        return Ok(());
    }

    let sql = format!(
        "SELECT l.provider_id, l.app_type, {model_sql}, l.latency_ms, l.first_token_ms, l.created_at
           FROM proxy_request_logs l
          WHERE l.created_at >= ?1 AND l.created_at < ?2 AND {eligible}"
    );
    let tx = conn.unchecked_transaction()?;
    for (run_first, run_last) in runs {
        // (day, provider, app, model) → entries
        let mut groups: std::collections::HashMap<(i64, String, String, String), Vec<Entry>> =
            std::collections::HashMap::new();
        {
            let mut stmt = tx.prepare_cached(&sql)?;
            let mut rows = stmt.query(params![run_first * DAY_SECS, (run_last + 1) * DAY_SECS])?;
            while let Some(row) = rows.next()? {
                let created_at = row.get::<_, i64>(5)?;
                let day = day_of(created_at);
                let entry = Entry {
                    latency: row.get::<_, i64>(3)?.clamp(0, i64::from(u32::MAX)) as u32,
                    first_token: row
                        .get::<_, Option<i64>>(4)?
                        .filter(|t| *t > 0)
                        .map_or(0, |t| t.min(i64::from(u32::MAX)) as u32),
                    offset: (created_at - day * DAY_SECS) as u32,
                };
                let key = (
                    day,
                    row.get_ref(0)?.as_str().unwrap_or_default().to_string(),
                    row.get_ref(1)?.as_str().unwrap_or_default().to_string(),
                    row.get_ref(2)?.as_str().unwrap_or_default().to_string(),
                );
                groups.entry(key).or_default().push(entry);
            }
        }
        let mut insert = tx.prepare_cached(
            "INSERT OR REPLACE INTO latency_day_cache
                (day, provider_id, app_type, model, row_count, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for ((day, provider, app, model), entries) in &groups {
            insert.execute(params![
                day,
                provider,
                app,
                model,
                entries.len() as i64,
                encode(entries)
            ])?;
        }
        // Marker rows: the day is filled (also when it had no rows).
        for day in run_first..=run_last {
            insert.execute(params![day, "", "", "", 0i64, Vec::<u8>::new()])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Every cached group of `[first, last]`, optionally of one (folded) app:
/// `f(day, provider_id, app_type, model, data)`.
pub fn for_each_group(
    conn: &Connection,
    first: i64,
    last: i64,
    app_filter: Option<(&str, &str)>,
    mut f: impl FnMut(i64, &str, &str, &str, &[u8]),
) -> Result<(), AppError> {
    let mut sql = String::from(
        "SELECT c.day, c.provider_id, c.app_type, c.model, c.data FROM latency_day_cache c
          WHERE c.day BETWEEN ?1 AND ?2 AND c.row_count > 0",
    );
    let app_value = app_filter.map(|(expr, value)| {
        sql.push_str(&format!(" AND {expr} = ?3"));
        value.to_string()
    });
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = match &app_value {
        Some(app) => stmt.query(params![first, last, app])?,
        None => stmt.query(params![first, last])?,
    };
    while let Some(row) = rows.next()? {
        let data = row.get_ref(4)?.as_blob().unwrap_or_default();
        f(
            row.get::<_, i64>(0)?,
            row.get_ref(1)?.as_str().unwrap_or_default(),
            row.get_ref(2)?.as_str().unwrap_or_default(),
            row.get_ref(3)?.as_str().unwrap_or_default(),
            data,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_days_are_closed_and_inside_the_range() {
        let d = DAY_SECS;
        // [day 10 00:00, day 13 23:59:59], today = 20 → days 10..=13.
        assert_eq!(full_days(10 * d, 14 * d - 1, 20), Some((10, 13)));
        // Partial edges are left out.
        assert_eq!(full_days(10 * d + 1, 14 * d - 2, 20), Some((11, 12)));
        // Today and later are never cached.
        assert_eq!(full_days(10 * d, 30 * d, 20), Some((10, 19)));
        // Less than a whole day.
        assert_eq!(full_days(10 * d + 5, 11 * d + 5, 20), None);
        assert_eq!(full_days(5, 3, 20), None);
    }

    #[test]
    fn entries_round_trip() {
        let entries = [
            Entry {
                latency: 1234,
                first_token: 0,
                offset: 86_399,
            },
            Entry {
                latency: u32::MAX,
                first_token: 77,
                offset: 0,
            },
        ];
        let data = encode(&entries);
        assert_eq!(data.len(), 24);
        assert_eq!(decode(&data).collect::<Vec<_>>(), entries);
    }
}

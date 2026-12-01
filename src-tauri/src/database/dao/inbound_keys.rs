//! Inbound API keys of the local proxy (CCS-711).
//!
//! Only a SHA-256 hash of each key is stored; the plaintext is shown once
//! when the key is created. Usage is attributed through
//! `proxy_request_logs.inbound_key_id`.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// A stored inbound key (without its hash).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "InboundKey"))]
#[serde(rename_all = "camelCase")]
pub struct InboundKeyRecord {
    pub id: String,
    pub name: String,
    /// The first characters of the key, for recognising it in lists.
    pub key_prefix: String,
    pub enabled: bool,
    pub daily_budget_usd: Option<f64>,
    pub monthly_budget_usd: Option<f64>,
    /// Model patterns this key may use (`*` wildcards); empty = any model.
    pub allowed_models: Vec<String>,
    pub created_at: i64,
    /// Requests per minute of this key (CCS-1308).
    #[serde(default)]
    pub rpm: Option<u32>,
    /// Tokens per minute of this key, charged with the request size.
    #[serde(default)]
    pub tpm: Option<u64>,
    /// Requests of this key in flight at once.
    #[serde(default)]
    pub max_concurrency: Option<u32>,
    /// Unix seconds after which the key is refused.
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// Apps (`claude`, `codex`, …) this key may call; empty = all.
    #[serde(default)]
    pub allowed_apps: Vec<String>,
    /// Last time the key authenticated a request (written in batches).
    #[serde(default)]
    pub last_used_at: Option<i64>,
    /// After a rotation, until when the previous secret still works.
    #[serde(default)]
    pub previous_valid_until: Option<i64>,
}

/// A key with its current hash and, after a rotation, the previous one.
#[derive(Debug, Clone)]
pub struct StoredInboundKey {
    pub record: InboundKeyRecord,
    pub hash: String,
    pub previous_hash: Option<String>,
}

/// Usage attributed to one key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InboundKeyUsage {
    pub requests_today: u64,
    pub cost_today_usd: f64,
    pub requests_month: u64,
    pub cost_month_usd: f64,
    pub last_used_at: Option<i64>,
}

fn json_list(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn to_json(list: &[String]) -> Result<String, AppError> {
    serde_json::to_string(list).map_err(|e| AppError::Database(e.to_string()))
}

fn row_to_stored(row: &rusqlite::Row) -> rusqlite::Result<StoredInboundKey> {
    let allowed: String = row.get(7)?;
    let apps: String = row.get(13)?;
    Ok(StoredInboundKey {
        record: InboundKeyRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            key_prefix: row.get(3)?,
            enabled: row.get::<_, i64>(4)? != 0,
            daily_budget_usd: row.get(5)?,
            monthly_budget_usd: row.get(6)?,
            allowed_models: json_list(&allowed),
            created_at: row.get(8)?,
            rpm: row.get(9)?,
            tpm: row.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u64),
            max_concurrency: row.get(11)?,
            expires_at: row.get(12)?,
            allowed_apps: json_list(&apps),
            last_used_at: row.get(14)?,
            previous_valid_until: row.get(16)?,
        },
        hash: row.get(2)?,
        previous_hash: row.get(15)?,
    })
}

const SELECT: &str = "SELECT id, name, key_hash, key_prefix, enabled, daily_budget_usd,
    monthly_budget_usd, allowed_models, created_at, rpm, tpm, max_concurrency, expires_at,
    allowed_apps, last_used_at, previous_key_hash, previous_valid_until FROM inbound_api_keys";

impl Database {
    /// Every key with its hashes, oldest first.
    pub fn list_inbound_keys_with_hash(&self) -> Result<Vec<StoredInboundKey>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn.prepare(&format!("{SELECT} ORDER BY created_at, id"))?;
        let rows = stmt.query_map([], row_to_stored)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Every key, oldest first.
    pub fn list_inbound_keys(&self) -> Result<Vec<InboundKeyRecord>, AppError> {
        Ok(self
            .list_inbound_keys_with_hash()?
            .into_iter()
            .map(|stored| stored.record)
            .collect())
    }

    pub fn get_inbound_key(&self, id: &str) -> Result<Option<InboundKeyRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        Ok(conn
            .query_row(&format!("{SELECT} WHERE id = ?1"), [id], row_to_stored)
            .optional()?
            .map(|stored| stored.record))
    }

    pub fn insert_inbound_key(
        &self,
        record: &InboundKeyRecord,
        key_hash: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO inbound_api_keys (id, name, key_hash, key_prefix, enabled,
                daily_budget_usd, monthly_budget_usd, allowed_models, created_at,
                rpm, tpm, max_concurrency, expires_at, allowed_apps)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                record.id,
                record.name,
                key_hash,
                record.key_prefix,
                record.enabled as i64,
                record.daily_budget_usd,
                record.monthly_budget_usd,
                to_json(&record.allowed_models)?,
                record.created_at,
                record.rpm,
                record.tpm.map(|v| v.min(i64::MAX as u64) as i64),
                record.max_concurrency,
                record.expires_at,
                to_json(&record.allowed_apps)?,
            ],
        )?;
        Ok(())
    }

    /// Updates the editable fields of a key (name, enabled flag, budgets,
    /// allowed models and apps, limits, expiry).
    pub fn update_inbound_key(&self, record: &InboundKeyRecord) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let changed = conn.execute(
            "UPDATE inbound_api_keys SET name = ?2, enabled = ?3, daily_budget_usd = ?4,
                monthly_budget_usd = ?5, allowed_models = ?6, rpm = ?7, tpm = ?8,
                max_concurrency = ?9, expires_at = ?10, allowed_apps = ?11 WHERE id = ?1",
            params![
                record.id,
                record.name,
                record.enabled as i64,
                record.daily_budget_usd,
                record.monthly_budget_usd,
                to_json(&record.allowed_models)?,
                record.rpm,
                record.tpm.map(|v| v.min(i64::MAX as u64) as i64),
                record.max_concurrency,
                record.expires_at,
                to_json(&record.allowed_apps)?,
            ],
        )?;
        Ok(changed > 0)
    }

    /// Gives a key a new secret (CCS-1308); the old hash keeps working until
    /// `previous_valid_until` (unix seconds), or not at all when `None`.
    pub fn rotate_inbound_key(
        &self,
        id: &str,
        new_hash: &str,
        new_prefix: &str,
        previous_valid_until: Option<i64>,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let changed = conn.execute(
            "UPDATE inbound_api_keys SET
                previous_key_hash = CASE WHEN ?4 IS NULL THEN NULL ELSE key_hash END,
                previous_valid_until = ?4, key_hash = ?2, key_prefix = ?3
             WHERE id = ?1",
            params![id, new_hash, new_prefix, previous_valid_until],
        )?;
        Ok(changed > 0)
    }

    /// Stores batched last-use times (unix seconds); never moves one back.
    pub fn touch_inbound_keys(&self, used: &[(String, i64)]) -> Result<(), AppError> {
        if used.is_empty() {
            return Ok(());
        }
        let mut conn = lock_conn!(self.conn);
        let tx = conn.transaction()?;
        for (id, at) in used {
            tx.execute(
                "UPDATE inbound_api_keys SET last_used_at = MAX(COALESCE(last_used_at, 0), ?2)
                 WHERE id = ?1",
                params![id, at],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_inbound_key(&self, id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        Ok(conn.execute("DELETE FROM inbound_api_keys WHERE id = ?1", [id])? > 0)
    }

    /// Cost (USD) attributed to `key_id` since `since` (unix seconds, a
    /// local midnight): detail rows plus the daily rollups of pruned days
    /// (CCS-1012), so a monthly budget does not reset early on day 31.
    pub fn inbound_key_spend_since(&self, key_id: &str, since: i64) -> Result<f64, AppError> {
        let conn = lock_conn!(self.conn);
        inbound_key_spend_since_on(&conn, key_id, since)
    }

    /// [`Self::inbound_key_spend_since`] for today and this month, read
    /// while holding the main connection, with the number of the last
    /// committed writer batch (CCS-1007): counters seeded from it skip the
    /// spend callbacks of batches up to that number.
    pub fn inbound_key_spend_seed(
        &self,
        key_id: &str,
        day_start: i64,
        month_start: i64,
    ) -> Result<(f64, f64, u64), AppError> {
        let conn = lock_conn!(self.conn);
        let batch = crate::proxy::usage::writer::committed_batches();
        Ok((
            inbound_key_spend_since_on(&conn, key_id, day_start)?,
            inbound_key_spend_since_on(&conn, key_id, month_start)?,
            batch,
        ))
    }

    /// Usage of every key that has requests since `month_start`, plus the
    /// time of its last request; `day_start` splits out today.
    pub fn inbound_key_usage(
        &self,
        day_start: i64,
        month_start: i64,
    ) -> Result<std::collections::HashMap<String, InboundKeyUsage>, AppError> {
        let conn = lock_conn!(self.conn);
        // CCS-1012: pruned days come from the per-key rollups.
        let mut stmt = conn.prepare(
            "SELECT k,
                COALESCE(SUM(CASE WHEN today THEN n ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN today THEN cost ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN month THEN n ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN month THEN cost ELSE 0 END), 0),
                MAX(last_at)
             FROM (
                SELECT inbound_key_id AS k, 1 AS n, CAST(total_cost_usd AS REAL) AS cost,
                    created_at >= ?1 AS today, created_at >= ?2 AS month, created_at AS last_at
                FROM proxy_request_logs
                WHERE inbound_key_id IS NOT NULL
                UNION ALL
                SELECT inbound_key_id, request_count, CAST(total_cost_usd AS REAL),
                    date >= ?3, date >= ?4, NULL
                FROM usage_daily_rollups
                WHERE inbound_key_id <> ''
                UNION ALL
                SELECT inbound_key_id, request_count, CAST(total_cost_usd AS REAL),
                    date >= ?3, date >= ?4, NULL
                FROM usage_daily_shadow_rollups
                WHERE inbound_key_id <> ''
             )
             GROUP BY k",
        )?;
        let rows = stmt.query_map(
            params![
                day_start,
                month_start,
                local_date(day_start),
                local_date(month_start)
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    InboundKeyUsage {
                        requests_today: r.get::<_, i64>(1)?.max(0) as u64,
                        cost_today_usd: r.get(2)?,
                        requests_month: r.get::<_, i64>(3)?.max(0) as u64,
                        cost_month_usd: r.get(4)?,
                        last_used_at: r.get(5)?,
                    },
                ))
            },
        )?;
        let mut out = std::collections::HashMap::new();
        for row in rows {
            let (id, usage) = row?;
            out.insert(id, usage);
        }
        Ok(out)
    }
}

/// The local calendar date (`YYYY-MM-DD`, the rollups' `date`) of `ts`.
fn local_date(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn inbound_key_spend_since_on(
    conn: &rusqlite::Connection,
    key_id: &str,
    since: i64,
) -> Result<f64, AppError> {
    Ok(conn.query_row(
        "SELECT
            COALESCE((SELECT SUM(CAST(total_cost_usd AS REAL)) FROM proxy_request_logs
                      WHERE inbound_key_id = ?1 AND created_at >= ?2), 0)
          + COALESCE((SELECT SUM(CAST(total_cost_usd AS REAL)) FROM usage_daily_rollups
                      WHERE inbound_key_id = ?1 AND date >= ?3), 0)
          + COALESCE((SELECT SUM(CAST(total_cost_usd AS REAL)) FROM usage_daily_shadow_rollups
                      WHERE inbound_key_id = ?1 AND date >= ?3), 0)",
        params![key_id, since, local_date(since)],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str) -> InboundKeyRecord {
        InboundKeyRecord {
            id: id.into(),
            name: format!("key {id}"),
            key_prefix: "ccsk-abc".into(),
            enabled: true,
            daily_budget_usd: Some(1.5),
            monthly_budget_usd: None,
            allowed_models: vec!["model-*".into()],
            created_at: 100,
            rpm: Some(2),
            tpm: None,
            max_concurrency: Some(1),
            expires_at: Some(5_000),
            allowed_apps: vec!["claude".into()],
            last_used_at: None,
            previous_valid_until: None,
        }
    }

    #[test]
    fn crud_round_trip() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.insert_inbound_key(&record("k1"), "hash1")?;
        assert_eq!(db.list_inbound_keys()?, vec![record("k1")]);
        assert_eq!(db.list_inbound_keys_with_hash()?[0].hash, "hash1");
        // The hash is unique.
        assert!(db.insert_inbound_key(&record("k2"), "hash1").is_err());

        let mut changed = record("k1");
        changed.enabled = false;
        changed.allowed_models.clear();
        assert!(db.update_inbound_key(&changed)?);
        assert_eq!(db.get_inbound_key("k1")?, Some(changed));

        // CCS-1308: rotation keeps the old hash for a grace period.
        assert!(db.rotate_inbound_key("k1", "hash2", "ccsk-new", Some(9_000))?);
        let stored = db.list_inbound_keys_with_hash()?.remove(0);
        assert_eq!(stored.hash, "hash2");
        assert_eq!(stored.previous_hash.as_deref(), Some("hash1"));
        assert_eq!(stored.record.previous_valid_until, Some(9_000));
        assert_eq!(stored.record.key_prefix, "ccsk-new");
        assert!(db.rotate_inbound_key("k1", "hash3", "ccsk-3", None)?);
        let stored = db.list_inbound_keys_with_hash()?.remove(0);
        assert_eq!(stored.previous_hash, None);

        // Last-use times are batched and never move back.
        db.touch_inbound_keys(&[("k1".into(), 300), ("k1".into(), 200)])?;
        assert_eq!(db.get_inbound_key("k1")?.unwrap().last_used_at, Some(300));

        assert!(db.delete_inbound_key("k1")?);
        assert!(db.list_inbound_keys()?.is_empty());
        assert!(!db.delete_inbound_key("k1")?);
        Ok(())
    }

    #[test]
    fn usage_and_spend_are_grouped_per_key() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            for (id, key, cost, at) in [
                ("r1", Some("k1"), "0.5", 50),
                ("r2", Some("k1"), "0.25", 150),
                ("r3", Some("k2"), "1", 150),
                ("r4", None, "9", 150),
            ] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        total_cost_usd, latency_ms, status_code, created_at, inbound_key_id)
                     VALUES (?1, 'p', 'claude', 'm', ?2, 1, 200, ?3, ?4)",
                    params![id, cost, at, key],
                )?;
            }
        }
        let usage = db.inbound_key_usage(100, 0)?;
        assert_eq!(usage.len(), 2);
        let k1 = &usage["k1"];
        assert_eq!(k1.requests_today, 1);
        assert_eq!(k1.requests_month, 2);
        assert!((k1.cost_today_usd - 0.25).abs() < 1e-9);
        assert!((k1.cost_month_usd - 0.75).abs() < 1e-9);
        assert_eq!(k1.last_used_at, Some(150));
        assert!((db.inbound_key_spend_since("k1", 100)? - 0.25).abs() < 1e-9);
        assert_eq!(db.inbound_key_spend_since("none", 0)?, 0.0);
        Ok(())
    }

    /// CCS-1012 AC: a 31-day-old keyed row is rolled up and the key's spend
    /// over that period (its "monthly" spend) is unchanged; so is the list
    /// view's month total.
    #[test]
    fn key_spend_survives_the_rollup() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp();
        let old = now - 31 * 86_400;
        {
            let conn = lock_conn!(db.conn);
            for (id, key, cost, at) in [
                ("old-1", Some("k1"), "0.40", old),
                ("old-2", Some("k1"), "0.10", old + 60),
                ("old-3", None, "5", old),
                ("new-1", Some("k1"), "0.25", now - 60),
            ] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        total_cost_usd, latency_ms, status_code, created_at, inbound_key_id)
                     VALUES (?1, 'p', 'claude', 'm', ?2, 1, 200, ?3, ?4)",
                    params![id, cost, at, key],
                )?;
            }
        }
        let since = old - 86_400;
        let before = db.inbound_key_spend_since("k1", since)?;
        let view_before = db.inbound_key_usage(now - 3_600, since)?["k1"].clone();
        assert!((before - 0.75).abs() < 1e-9);

        assert_eq!(db.rollup_and_prune(30)?, 3);
        let after = db.inbound_key_spend_since("k1", since)?;
        assert!((after - before).abs() < 1e-9, "{after} != {before}");
        let view_after = db.inbound_key_usage(now - 3_600, since)?["k1"].clone();
        assert_eq!(view_after.requests_month, view_before.requests_month);
        assert!((view_after.cost_month_usd - view_before.cost_month_usd).abs() < 1e-9);
        assert_eq!(view_after.requests_today, 1);
        // Rows without a key stay unattributed.
        let unkeyed: i64 = lock_conn!(db.conn).query_row(
            "SELECT COUNT(*) FROM usage_daily_rollups WHERE inbound_key_id = ''",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(unkeyed, 1);
        Ok(())
    }
}

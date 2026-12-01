//! REF-23: built-in model pricing, embedded as JSON.
//!
//! `pricing/seed.json` holds the rows inserted (`INSERT OR IGNORE`) on every
//! start; `pricing/repair.json` holds corrections applied only to rows that
//! still carry the previous built-in values (user edits are never touched).
//! Prices are USD per million tokens, kept as strings so the stored text is
//! exactly what was written here. `note` is a free-form comment.

use crate::error::AppError;
use rusqlite::Connection;
use serde::Deserialize;

const SEED_JSON: &str = include_str!("pricing/seed.json");
const REPAIR_JSON: &str = include_str!("pricing/repair.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SeedRow {
    #[serde(default)]
    #[allow(dead_code)]
    pub note: Option<String>,
    pub model_id: String,
    pub display_name: String,
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_creation: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RepairRow {
    #[serde(default)]
    #[allow(dead_code)]
    pub note: Option<String>,
    pub model_id: String,
    pub display_name: String,
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_creation: String,
    pub old_input: String,
    pub old_output: String,
    pub old_cache_read: String,
    pub old_cache_creation: String,
}

fn parse<T: serde::de::DeserializeOwned>(name: &str, json: &str) -> Result<Vec<T>, AppError> {
    serde_json::from_str(json).map_err(|e| {
        let e = format!("{name}: {e}");
        AppError::Database(crate::tr!("schema.insertPricingFailed", e))
    })
}

pub(crate) fn seed_rows() -> Result<Vec<SeedRow>, AppError> {
    parse("seed.json", SEED_JSON)
}

pub(crate) fn repair_rows() -> Result<Vec<RepairRow>, AppError> {
    parse("repair.json", REPAIR_JSON)
}

/// Inserts the built-in prices; existing rows (built-in or custom) are kept.
pub(crate) fn seed_model_pricing(conn: &Connection) -> Result<(), AppError> {
    let rows = seed_rows()?;
    let mut stmt = conn
        .prepare(
            "INSERT OR IGNORE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(|e| AppError::Database(crate::tr!("schema.preparePricingStmtFailed", e)))?;
    for row in &rows {
        stmt.execute(rusqlite::params![
            row.model_id,
            row.display_name,
            row.input,
            row.output,
            row.cache_read,
            row.cache_creation
        ])
        .map_err(|e| AppError::Database(crate::tr!("schema.insertPricingFailed", e)))?;
    }
    log::info!("已插入 {} 条默认模型定价数据", rows.len());
    Ok(())
}

/// Updates rows that still hold the previous built-in price to the current one.
pub(crate) fn repair_current_model_pricing(conn: &Connection) -> Result<(), AppError> {
    for row in repair_rows()? {
        conn.execute(
            "UPDATE model_pricing SET
                display_name = ?2,
                input_cost_per_million = ?3,
                output_cost_per_million = ?4,
                cache_read_cost_per_million = ?5,
                cache_creation_cost_per_million = ?6
             WHERE model_id = ?1
               AND input_cost_per_million = ?7
               AND output_cost_per_million = ?8
               AND cache_read_cost_per_million = ?9
               AND cache_creation_cost_per_million = ?10",
            rusqlite::params![
                row.model_id,
                row.display_name,
                row.input,
                row.output,
                row.cache_read,
                row.cache_creation,
                row.old_input,
                row.old_output,
                row.old_cache_read,
                row.old_cache_creation
            ],
        )
        .map_err(|e| {
            AppError::Database(crate::tr!(
                "schema.repairModelPricingFailed",
                model_id = row.model_id,
                e
            ))
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(lines: impl IntoIterator<Item = Vec<String>>) -> (usize, String) {
        let mut hasher = Sha256::new();
        let mut count = 0;
        for fields in lines {
            hasher.update(fields.join("|"));
            hasher.update("\n");
            count += 1;
        }
        (count, format!("{:x}", hasher.finalize()))
    }

    fn seeded_table() -> Connection {
        let conn = Connection::open_in_memory().expect("open");
        conn.execute(
            "CREATE TABLE model_pricing (
                model_id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                input_cost_per_million TEXT NOT NULL,
                output_cost_per_million TEXT NOT NULL,
                cache_read_cost_per_million TEXT NOT NULL DEFAULT '0',
                cache_creation_cost_per_million TEXT NOT NULL DEFAULT '0'
            )",
            [],
        )
        .expect("create");
        seed_model_pricing(&conn).expect("seed");
        conn
    }

    fn table_rows(conn: &Connection) -> Vec<Vec<String>> {
        let mut stmt = conn
            .prepare(
                "SELECT model_id, display_name, input_cost_per_million, output_cost_per_million,
                        cache_read_cost_per_million, cache_creation_cost_per_million
                 FROM model_pricing ORDER BY rowid",
            )
            .expect("prepare");
        stmt.query_map([], |r| (0..6).map(|i| r.get::<_, String>(i)).collect())
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    /// The seeded table is byte-for-byte what the former Rust literal in
    /// `schema.rs::seed_model_pricing` produced (digest taken from that code).
    #[test]
    fn seed_json_produces_the_pinned_rows() {
        let conn = seeded_table();
        assert_eq!(
            digest(table_rows(&conn)),
            (174, SEED_DB_DIGEST.to_string()),
            "model_pricing seed changed; update the digest only for an intended price change"
        );
    }

    /// The repair list is the same, in order, as the former literal in
    /// `schema.rs::repair_current_model_pricing`.
    #[test]
    fn repair_json_matches_the_pinned_list() {
        let rows = repair_rows().expect("parse");
        let lines = rows.into_iter().map(|r| {
            vec![
                r.model_id,
                r.display_name,
                r.input,
                r.output,
                r.cache_read,
                r.cache_creation,
                r.old_input,
                r.old_output,
                r.old_cache_read,
                r.old_cache_creation,
            ]
        });
        assert_eq!(digest(lines), (27, REPAIR_DIGEST.to_string()));
    }

    #[test]
    fn repair_updates_only_rows_still_at_the_old_price() {
        let conn = seeded_table();
        let fix = repair_rows()
            .expect("parse")
            .into_iter()
            .next()
            .expect("one fix");
        conn.execute(
            "UPDATE model_pricing SET input_cost_per_million = ?2, output_cost_per_million = ?3,
                    cache_read_cost_per_million = ?4, cache_creation_cost_per_million = ?5
             WHERE model_id = ?1",
            rusqlite::params![
                fix.model_id,
                fix.old_input,
                fix.old_output,
                fix.old_cache_read,
                fix.old_cache_creation
            ],
        )
        .expect("set old price");
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing VALUES ('my-model', 'Mine', '9', '9', '0', '0')",
            [],
        )
        .expect("custom row");
        repair_current_model_pricing(&conn).expect("repair");
        let cache_creation: String = conn
            .query_row(
                "SELECT cache_creation_cost_per_million FROM model_pricing WHERE model_id = ?1",
                [&fix.model_id],
                |r| r.get(0),
            )
            .expect("row");
        assert_eq!(cache_creation, fix.cache_creation);
        let custom: String = conn
            .query_row(
                "SELECT input_cost_per_million FROM model_pricing WHERE model_id = 'my-model'",
                [],
                |r| r.get(0),
            )
            .expect("custom");
        assert_eq!(custom, "9");
    }

    const SEED_DB_DIGEST: &str = "56590d3fa85adae2d9c4e39520c86663a310737e33dcf738a86223dda381479e";
    const REPAIR_DIGEST: &str = "b829e88c88635ee7c72da5d999748bb63b70a0ffbd0de1bddf7cb0b0f38e16f0";
}

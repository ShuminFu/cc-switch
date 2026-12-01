//! Per-entity sync merge with tombstones (CCS-724).
//!
//! Sync used to replace whole tables with the remote bundle. Now a download
//! merges row by row (rows keyed by their primary key, as in the bundle)
//! against the *base*: the hashes of the rows of the snapshot this device
//! last uploaded or applied for that remote.
//!
//! * Row changed only remotely (local still equals the base) → remote wins,
//!   including deletions.
//! * Row changed only locally → local wins.
//! * Row changed on both sides to different values → a conflict.
//! * Row unknown to the base (first sync, or added since): local-only and
//!   remote-only rows are kept, unless the other side holds a newer
//!   tombstone for it.
//!
//! Every write to a synced table maintains `sync_row_meta` through triggers
//! (`updated_at` in ms, this device's `device_id`, `deleted` = tombstone).
//! `sync_row_meta` is itself synced, so tombstones travel; it is merged by
//! keeping the newest entry per row. While a bundle is imported a guard row
//! in `sync_apply_guard` silences the triggers, so imported rows keep the
//! metadata they arrived with.
//!
//! Tombstones are pruned ([`prune_tombstones`]) once they are older than
//! [`TOMBSTONE_HORIZON_MS`] *and* no merge base of this device still lists
//! the row, i.e. every remote this device syncs with has a snapshot without
//! it (the deletion reached it). A tombstone is only needed when the other
//! side holds the row and has no base entry for it — a device that synced
//! the row before deletes it through its base instead — so the horizon
//! covers devices that have not synced for that long or join with an old
//! copy of the data. Other devices' bases are not known here; with no base
//! stored at all, only the longer [`TOMBSTONE_HORIZON_NO_BASE_MS`] applies.
//! The merged `sync_row_meta` is a union, so a pruned tombstone can come
//! back from a remote until every device has pruned it; pruning again after
//! the next sync removes it.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::Connection;
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};

use super::sync_bundle::{SyncBundle, TableData};
use crate::error::AppError;

pub(crate) const ROW_META_TABLE: &str = "sync_row_meta";

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Minimum age of a tombstone before it is pruned (CCS-724).
pub(crate) const TOMBSTONE_HORIZON_MS: i64 = 90 * DAY_MS;
/// Minimum age when this device has no merge base at all.
pub(crate) const TOMBSTONE_HORIZON_NO_BASE_MS: i64 = 365 * DAY_MS;

/// Per table, per row key: hash of the row as last synced.
pub(crate) type MergeBase = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowConflict {
    pub table: String,
    pub row_key: String,
}

#[derive(Debug)]
pub(crate) struct MergeOutcome {
    pub bundle: SyncBundle,
    pub conflicts: Vec<RowConflict>,
    /// Tables whose rows changed on the remote side since the base.
    pub remote_changed: BTreeSet<String>,
    /// Tables whose rows changed locally since the base.
    pub local_changed: BTreeSet<String>,
}

fn db_err(context: &'static str) -> impl Fn(rusqlite::Error) -> AppError {
    move |e| AppError::Database(format!("{context}: {e}"))
}

// ---- schema ----------------------------------------------------------------

fn primary_key_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")
        .map_err(db_err("读取表结构失败"))?;
    let cols = stmt
        .query_map([table], |r| r.get::<_, String>(0))
        .map_err(db_err("读取表结构失败"))?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
        .map_err(db_err("读取表结构失败"))?;
    let cols = stmt
        .query_map([table], |r| r.get::<_, String>(0))
        .map_err(db_err("读取表结构失败"))?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, AppError> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .map_err(db_err("读取表结构失败"))
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Creates the merge metadata tables and the triggers on every synced
/// table (idempotent; run on fresh databases and by the v18 → v19
/// migration).
pub(crate) fn ensure_sync_merge_meta(conn: &Connection) -> Result<(), AppError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_row_meta (
            tbl TEXT NOT NULL,
            row_key TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            device_id TEXT NOT NULL DEFAULT '',
            deleted INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (tbl, row_key)
        );
        CREATE TABLE IF NOT EXISTS sync_device (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            device_id TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sync_apply_guard (id INTEGER PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS sync_merge_base (
            remote_key TEXT PRIMARY KEY,
            base TEXT NOT NULL
        );",
    )
    .map_err(db_err("创建同步合并元数据表失败"))?;
    conn.execute(
        "INSERT OR IGNORE INTO sync_device (id, device_id) VALUES (1, ?1)",
        [uuid::Uuid::new_v4().to_string()],
    )
    .map_err(db_err("初始化设备 ID 失败"))?;

    for (table, class) in super::sync_tables::TABLE_SYNC_CLASSES {
        if *class != super::sync_tables::SyncClass::Synced
            || *table == ROW_META_TABLE
            || !table_exists(conn, table)?
        {
            continue;
        }
        let pk = primary_key_columns(conn, table)?;
        if pk.is_empty() {
            continue;
        }
        let key = |row: &str| {
            format!(
                "json_array({})",
                pk.iter()
                    .map(|c| format!("{row}.{}", quote(c)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        // CCS-905: an UPDATE only counts when a synced column changed, so a
        // no-op write or a device-local column (e.g. `is_current`) leaves
        // the row's metadata alone.
        let local_cols = super::sync_tables::device_local_columns_of(table);
        let changed_cols: Vec<String> = table_columns(conn, table)?
            .into_iter()
            .filter(|c| !local_cols.contains(&c.as_str()))
            .map(|c| format!("OLD.{q} IS NOT NEW.{q}", q = quote(&c)))
            .collect();
        for (event, row, deleted) in [
            ("INSERT", "NEW", 0),
            ("UPDATE", "NEW", 0),
            ("DELETE", "OLD", 1),
        ] {
            let trigger = quote(&format!("sync_meta_{table}_{}", event.to_lowercase()));
            let mut when = vec!["NOT EXISTS (SELECT 1 FROM sync_apply_guard)".to_string()];
            if event == "UPDATE" && !changed_cols.is_empty() {
                when.push(format!("({})", changed_cols.join(" OR ")));
            }
            // CCS-909: device-local settings keys are not sync changes.
            if *table == "settings" {
                when.push(format!(
                    "NOT {}",
                    super::sync_tables::device_local_setting_sql(&format!("{row}.\"key\""))
                ));
            }
            // Recreated on every start, so the guards follow the schema.
            conn.execute_batch(&format!("DROP TRIGGER IF EXISTS {trigger};"))
                .map_err(db_err("创建同步合并触发器失败"))?;
            let sql = format!(
                "CREATE TRIGGER {trigger} AFTER {event} ON {table}
                 WHEN {when}
                 BEGIN
                   INSERT OR REPLACE INTO sync_row_meta (tbl, row_key, updated_at, device_id, deleted)
                   VALUES ('{name}', {key},
                           CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER),
                           COALESCE((SELECT device_id FROM sync_device WHERE id = 1), ''),
                           {deleted});
                 END;",
                when = when.join(" AND "),
                table = quote(table),
                name = table.replace('\'', "''"),
                key = key(row),
            );
            conn.execute_batch(&sql)
                .map_err(db_err("创建同步合并触发器失败"))?;
        }
    }
    Ok(())
}

/// The merge base stored for `remote_key`. It lives in the database (a
/// device-local table) so that it always describes this database: a
/// replaced or restored database brings its own base, or none.
pub(crate) fn load_base(conn: &Connection, remote_key: &str) -> Option<MergeBase> {
    conn.query_row(
        "SELECT base FROM sync_merge_base WHERE remote_key = ?1",
        [remote_key],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|text| serde_json::from_str(&text).ok())
}

pub(crate) fn store_base(
    conn: &Connection,
    remote_key: &str,
    base: &MergeBase,
) -> Result<(), AppError> {
    let text = serde_json::to_string(base).map_err(|e| AppError::JsonSerialize { source: e })?;
    conn.execute(
        "INSERT OR REPLACE INTO sync_merge_base (remote_key, base) VALUES (?1, ?2)",
        [remote_key, text.as_str()],
    )
    .map_err(db_err("保存同步合并基线失败"))?;
    Ok(())
}

fn all_bases(conn: &Connection) -> Result<Vec<MergeBase>, AppError> {
    let mut stmt = conn
        .prepare("SELECT base FROM sync_merge_base")
        .map_err(db_err("读取同步合并基线失败"))?;
    let texts: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db_err("读取同步合并基线失败"))?
        .filter_map(Result::ok)
        .collect();
    // An unreadable base cannot vouch for anything: nothing is pruned.
    texts
        .iter()
        .map(|text| {
            serde_json::from_str(text)
                .map_err(|e| AppError::Database(format!("同步合并基线无法解析，跳过墓碑清理: {e}")))
        })
        .collect()
}

/// Deletes tombstones that are safe to forget (see the module docs) and
/// returns how many were removed.
pub(crate) fn prune_tombstones(conn: &Connection, now_ms: i64) -> Result<usize, AppError> {
    let bases = all_bases(conn)?;
    let horizon = if bases.is_empty() {
        TOMBSTONE_HORIZON_NO_BASE_MS
    } else {
        TOMBSTONE_HORIZON_MS
    };
    let cutoff = now_ms.saturating_sub(horizon);
    let candidates: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT tbl, row_key FROM sync_row_meta WHERE deleted != 0 AND updated_at < ?1",
            )
            .map_err(db_err("读取同步墓碑失败"))?;
        let rows = stmt
            .query_map([cutoff], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db_err("读取同步墓碑失败"))?
            .filter_map(Result::ok)
            .collect();
        rows
    };
    let mut pruned = 0;
    for (table, key) in candidates {
        let listed = bases
            .iter()
            .any(|base| base.get(&table).is_some_and(|rows| rows.contains_key(&key)));
        if listed {
            continue;
        }
        pruned += conn
            .execute(
                "DELETE FROM sync_row_meta WHERE tbl = ?1 AND row_key = ?2 AND deleted != 0 AND updated_at < ?3",
                rusqlite::params![table, key, cutoff],
            )
            .map_err(db_err("清理同步墓碑失败"))?;
    }
    Ok(pruned)
}

/// Silences the metadata triggers while a bundle is written.
pub(crate) fn set_apply_guard(conn: &Connection, on: bool) -> Result<(), AppError> {
    let sql = if on {
        "INSERT OR IGNORE INTO sync_apply_guard (id) VALUES (1)"
    } else {
        "DELETE FROM sync_apply_guard"
    };
    conn.execute(sql, [])
        .map_err(db_err("更新同步写入保护失败"))?;
    Ok(())
}

/// Primary-key columns of every table of `bundle` known to `conn`.
pub(crate) fn primary_keys_for(
    conn: &Connection,
    bundles: &[&SyncBundle],
) -> Result<BTreeMap<String, Vec<String>>, AppError> {
    let mut out = BTreeMap::new();
    for bundle in bundles {
        for tables in bundle.entities.values() {
            for table in tables.keys() {
                if out.contains_key(table) || !table_exists(conn, table)? {
                    continue;
                }
                out.insert(table.clone(), primary_key_columns(conn, table)?);
            }
        }
    }
    Ok(out)
}

// ---- rows ------------------------------------------------------------------

fn row_key(columns: &[String], row: &[JsonValue], pk: &[String]) -> Option<String> {
    let mut key = Vec::with_capacity(pk.len());
    for col in pk {
        let idx = columns.iter().position(|c| c == col)?;
        key.push(row.get(idx).cloned().unwrap_or(JsonValue::Null));
    }
    serde_json::to_string(&key).ok()
}

fn row_object(columns: &[String], row: &[JsonValue]) -> BTreeMap<String, JsonValue> {
    columns
        .iter()
        .enumerate()
        .map(|(i, c)| (c.clone(), row.get(i).cloned().unwrap_or(JsonValue::Null)))
        .collect()
}

fn hash_object(object: &BTreeMap<String, JsonValue>) -> String {
    let canonical = serde_json::to_string(object).unwrap_or_default();
    format!("{:x}", Sha256::digest(canonical.as_bytes()))
}

/// Hash of a row's synced content: device-local columns (CCS-905) are left
/// out, so a provider switch never makes a row differ between devices.
fn row_hash(table: &str, columns: &[String], row: &[JsonValue]) -> String {
    let local = super::sync_tables::device_local_columns_of(table);
    let mut object = row_object(columns, row);
    object.retain(|column, _| !local.contains(&column.as_str()));
    hash_object(&object)
}

/// The hash a base stored before CCS-905 holds for `row` if its
/// device-local columns had held `local_values`.
fn legacy_row_hash(
    columns: &[String],
    row: &[JsonValue],
    local_values: &BTreeMap<String, JsonValue>,
) -> String {
    let mut object = row_object(columns, row);
    for (column, value) in local_values {
        if let Some(slot) = object.get_mut(column) {
            *slot = value.clone();
        }
    }
    hash_object(&object)
}

/// One-time re-hash of a merge base written before CCS-905, whose hashes
/// covered the device-local columns: a base entry that matches the local or
/// remote row up to those columns is replaced by the row's current hash.
/// Without it the first sync after the upgrade would see every provider as
/// changed on both sides (a conflict). The candidate values of the
/// device-local columns are each side's own, the other side's, and all-0 /
/// all-1 (the base's `is_current` may differ from both sides). The base
/// stored after that sync uses the current hash, so this only matters once.
fn rehash_legacy_base(
    table: &str,
    columns: &[String],
    base: &BTreeMap<String, String>,
    local_rows: &BTreeMap<String, Vec<JsonValue>>,
    remote_rows: &BTreeMap<String, Vec<JsonValue>>,
) -> BTreeMap<String, String> {
    let local_cols: Vec<&str> = super::sync_tables::device_local_columns_of(table)
        .iter()
        .copied()
        .filter(|c| columns.iter().any(|col| col == c))
        .collect();
    if local_cols.is_empty() {
        return base.clone();
    }
    let values_of = |row: &[JsonValue]| -> BTreeMap<String, JsonValue> {
        row_object(columns, row)
            .into_iter()
            .filter(|(c, _)| local_cols.contains(&c.as_str()))
            .collect()
    };
    let constant = |value: i64| -> BTreeMap<String, JsonValue> {
        local_cols
            .iter()
            .map(|c| (c.to_string(), JsonValue::from(value)))
            .collect()
    };
    let mut out = base.clone();
    for (key, stored) in out.iter_mut() {
        let lr = local_rows.get(key);
        let rr = remote_rows.get(key);
        let sides = [lr, rr];
        if sides
            .iter()
            .flatten()
            .any(|row| &row_hash(table, columns, row) == stored)
        {
            continue;
        }
        let mut options: Vec<BTreeMap<String, JsonValue>> =
            sides.iter().flatten().map(|row| values_of(row)).collect();
        options.push(constant(0));
        options.push(constant(1));
        let matched = sides.iter().flatten().find(|row| {
            options
                .iter()
                .any(|values| &legacy_row_hash(columns, row, values) == stored)
        });
        if let Some(row) = matched {
            *stored = row_hash(table, columns, row);
        }
    }
    out
}

fn tables_of(bundle: &SyncBundle) -> BTreeMap<String, (String, &TableData)> {
    bundle
        .entities
        .iter()
        .flat_map(|(entity, tables)| {
            tables
                .iter()
                .map(move |(name, data)| (name.clone(), (entity.clone(), data)))
        })
        .collect()
}

/// Hashes of every keyed row of `bundle` (the base after a sync).
pub(crate) fn base_of(bundle: &SyncBundle, pks: &BTreeMap<String, Vec<String>>) -> MergeBase {
    let mut base = MergeBase::new();
    for (table, (_, data)) in tables_of(bundle) {
        let Some(pk) = pks.get(&table).filter(|pk| !pk.is_empty()) else {
            continue;
        };
        let rows = base.entry(table.clone()).or_default();
        for row in &data.rows {
            if let Some(key) = row_key(&data.columns, row, pk) {
                rows.insert(key, row_hash(&table, &data.columns, row));
            }
        }
    }
    base
}

/// `(updated_at, deleted)` per (table, row key) from a bundle's
/// `sync_row_meta` rows.
fn meta_of(bundle: &SyncBundle) -> BTreeMap<(String, String), (i64, bool)> {
    let mut out = BTreeMap::new();
    let tables = tables_of(bundle);
    let Some((_, data)) = tables.get(ROW_META_TABLE) else {
        return out;
    };
    let idx = |name: &str| data.columns.iter().position(|c| c == name);
    let (Some(t), Some(k), Some(u), Some(d)) = (
        idx("tbl"),
        idx("row_key"),
        idx("updated_at"),
        idx("deleted"),
    ) else {
        return out;
    };
    for row in &data.rows {
        let (Some(table), Some(key)) = (row[t].as_str(), row[k].as_str()) else {
            continue;
        };
        out.insert(
            (table.to_string(), key.to_string()),
            (
                row[u].as_i64().unwrap_or(0),
                row[d].as_i64().unwrap_or(0) != 0,
            ),
        );
    }
    out
}

/// Maps `row` (with `from` columns) onto `to` columns (missing → null).
fn reshape(from: &[String], row: &[JsonValue], to: &[String]) -> Vec<JsonValue> {
    to.iter()
        .map(|c| {
            from.iter()
                .position(|f| f == c)
                .and_then(|i| row.get(i).cloned())
                .unwrap_or(JsonValue::Null)
        })
        .collect()
}

fn merge_meta_table(local: Option<&TableData>, remote: Option<&TableData>) -> Option<TableData> {
    let columns = remote.or(local)?.columns.clone();
    let k_t = columns.iter().position(|c| c == "tbl");
    let k_k = columns.iter().position(|c| c == "row_key");
    let k_u = columns.iter().position(|c| c == "updated_at");
    let (Some(k_t), Some(k_k), Some(k_u)) = (k_t, k_k, k_u) else {
        return remote.or(local).cloned();
    };
    let mut rows: BTreeMap<(String, String), Vec<JsonValue>> = BTreeMap::new();
    for data in [local, remote].into_iter().flatten() {
        for row in &data.rows {
            let row = reshape(&data.columns, row, &columns);
            let key = (
                row[k_t].as_str().unwrap_or("").to_string(),
                row[k_k].as_str().unwrap_or("").to_string(),
            );
            let newer = rows
                .get(&key)
                .is_none_or(|old| row[k_u].as_i64().unwrap_or(0) >= old[k_u].as_i64().unwrap_or(0));
            if newer {
                rows.insert(key, row);
            }
        }
    }
    Some(TableData {
        columns,
        rows: rows.into_values().collect(),
    })
}

/// Three-way merge of `local` and `remote` against `base`. A conflicting
/// row keeps the remote version in the merged bundle; callers that must not
/// lose local edits check `conflicts` first.
pub(crate) fn merge(
    base: &MergeBase,
    local: &SyncBundle,
    remote: &SyncBundle,
    pks: &BTreeMap<String, Vec<String>>,
) -> MergeOutcome {
    let local_tables = tables_of(local);
    let remote_tables = tables_of(remote);
    let local_meta = meta_of(local);
    let remote_meta = meta_of(remote);
    let empty = BTreeMap::new();

    let mut conflicts = Vec::new();
    let mut remote_changed = BTreeSet::new();
    let mut local_changed = BTreeSet::new();
    let mut entities: BTreeMap<String, BTreeMap<String, TableData>> = BTreeMap::new();

    let names: BTreeSet<&String> = local_tables.keys().chain(remote_tables.keys()).collect();
    for table in names {
        let l = local_tables.get(table);
        let r = remote_tables.get(table);
        let entity = r.or(l).map(|(e, _)| e.clone()).unwrap_or_default();
        if table == ROW_META_TABLE {
            if let Some(data) = merge_meta_table(l.map(|(_, d)| *d), r.map(|(_, d)| *d)) {
                entities
                    .entry(entity)
                    .or_default()
                    .insert(table.clone(), data);
            }
            continue;
        }
        let pk = pks.get(table).filter(|pk| !pk.is_empty());
        let (Some(pk), Some((_, rd))) = (pk, r) else {
            // Without a key (or a remote side) there is nothing to merge
            // row by row: keep the remote table, else the local one.
            if let Some((_, data)) = r.or(l) {
                entities
                    .entry(entity)
                    .or_default()
                    .insert(table.clone(), (*data).clone());
            }
            continue;
        };
        let columns = rd.columns.clone();
        let keyed = |data: &TableData| -> BTreeMap<String, Vec<JsonValue>> {
            data.rows
                .iter()
                .filter_map(|row| {
                    let row = reshape(&data.columns, row, &columns);
                    row_key(&columns, &row, pk).map(|k| (k, row))
                })
                .collect()
        };
        let remote_rows = keyed(rd);
        let local_rows = l.map(|(_, d)| keyed(d)).unwrap_or_default();
        let table_base = rehash_legacy_base(
            table,
            &columns,
            base.get(table).unwrap_or(&empty),
            &local_rows,
            &remote_rows,
        );

        let keys: BTreeSet<&String> = local_rows.keys().chain(remote_rows.keys()).collect();
        let mut out_rows = Vec::new();
        for key in keys {
            let lr = local_rows.get(key);
            let rr = remote_rows.get(key);
            let lh = lr.map(|row| row_hash(table, &columns, row));
            let rh = rr.map(|row| row_hash(table, &columns, row));
            if lh == rh {
                if let Some(row) = rr {
                    out_rows.push(row.clone());
                }
                continue;
            }
            let meta_key = (table.clone(), key.clone());
            let chosen = match table_base.get(key) {
                Some(b) => {
                    let local_same = lh.as_ref() == Some(b);
                    let remote_same = rh.as_ref() == Some(b);
                    if local_same {
                        remote_changed.insert(table.clone());
                        rr
                    } else if remote_same {
                        local_changed.insert(table.clone());
                        lr
                    } else {
                        remote_changed.insert(table.clone());
                        local_changed.insert(table.clone());
                        conflicts.push(RowConflict {
                            table: table.clone(),
                            row_key: key.clone(),
                        });
                        rr
                    }
                }
                None => match (lr, rr) {
                    (Some(row), None) => {
                        // Local addition, unless the remote deleted it later.
                        let deleted_remotely = remote_meta
                            .get(&meta_key)
                            .filter(|(_, deleted)| *deleted)
                            .is_some_and(|(at, _)| {
                                local_meta.get(&meta_key).is_none_or(|(l_at, _)| at >= l_at)
                            });
                        if deleted_remotely {
                            remote_changed.insert(table.clone());
                            None
                        } else {
                            local_changed.insert(table.clone());
                            Some(row)
                        }
                    }
                    (None, Some(row)) => {
                        let deleted_locally = local_meta
                            .get(&meta_key)
                            .filter(|(_, deleted)| *deleted)
                            .is_some_and(|(at, _)| {
                                remote_meta
                                    .get(&meta_key)
                                    .is_none_or(|(r_at, _)| at >= r_at)
                            });
                        if deleted_locally {
                            local_changed.insert(table.clone());
                            None
                        } else {
                            remote_changed.insert(table.clone());
                            Some(row)
                        }
                    }
                    _ => {
                        remote_changed.insert(table.clone());
                        local_changed.insert(table.clone());
                        conflicts.push(RowConflict {
                            table: table.clone(),
                            row_key: key.clone(),
                        });
                        rr
                    }
                },
            };
            if let Some(row) = chosen {
                out_rows.push(row.clone());
            }
        }
        entities.entry(entity).or_default().insert(
            table.clone(),
            TableData {
                columns,
                rows: out_rows,
            },
        );
    }

    MergeOutcome {
        bundle: SyncBundle {
            format: remote.format.clone(),
            version: remote.version,
            db_compat_version: remote.db_compat_version,
            entities,
        },
        conflicts,
        remote_changed,
        local_changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use serde_json::json;

    fn exec(db: &Database, sql: &str) {
        db.conn.lock().unwrap().execute_batch(sql).unwrap();
    }

    fn provider_names(db: &Database) -> Vec<(String, String)> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, name FROM providers ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn pks(db: &Database, bundles: &[&SyncBundle]) -> BTreeMap<String, Vec<String>> {
        primary_keys_for(&db.conn.lock().unwrap(), bundles).unwrap()
    }

    /// Two devices that synced the same snapshot.
    fn two_devices() -> (Database, Database, MergeBase) {
        let a = Database::memory().unwrap();
        exec(
            &a,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES
               ('p1', 'claude', 'One', '{}'), ('p2', 'claude', 'Two', '{}'),
               ('p3', 'claude', 'Three', '{}');",
        );
        let snapshot = a.export_sync_bundle().unwrap();
        let b = Database::memory().unwrap();
        b.import_sync_bundle(&snapshot).unwrap();
        let base = base_of(&snapshot, &pks(&a, &[&snapshot]));
        (a, b, base)
    }

    #[test]
    fn edits_to_different_providers_merge_without_conflict() {
        let (a, b, base) = two_devices();
        // Device A renames p1 and deletes p3; device B renames p2 and adds p4.
        exec(&a, "UPDATE providers SET name = 'One (A)' WHERE id = 'p1';");
        exec(&a, "DELETE FROM providers WHERE id = 'p3';");
        exec(&b, "UPDATE providers SET name = 'Two (B)' WHERE id = 'p2';");
        exec(
            &b,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p4', 'claude', 'Four', '{}');",
        );

        // A uploads; B downloads and merges.
        let remote = a.export_sync_bundle().unwrap();
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&b, &[&local, &remote]));
        assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
        b.import_sync_bundle(&outcome.bundle).unwrap();
        assert_eq!(
            provider_names(&b),
            vec![
                ("p1".into(), "One (A)".into()),
                ("p2".into(), "Two (B)".into()),
                ("p4".into(), "Four".into()),
            ]
        );
        assert!(outcome.remote_changed.contains("providers"));
        assert!(outcome.local_changed.contains("providers"));
    }

    #[test]
    fn same_row_edited_on_both_devices_is_a_conflict() {
        let (a, b, base) = two_devices();
        exec(&a, "UPDATE providers SET name = 'A' WHERE id = 'p1';");
        exec(&b, "UPDATE providers SET name = 'B' WHERE id = 'p1';");
        let remote = a.export_sync_bundle().unwrap();
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&b, &[&local, &remote]));
        assert_eq!(outcome.conflicts.len(), 1);
        assert_eq!(outcome.conflicts[0].table, "providers");
        assert_eq!(
            outcome.conflicts[0].row_key,
            json!(["p1", "claude"]).to_string()
        );
    }

    #[test]
    fn tombstones_delete_rows_unknown_to_the_base() {
        // Device B never synced p3's deletion base: no base at all.
        let (a, b, _) = two_devices();
        exec(&a, "DELETE FROM providers WHERE id = 'p3';");
        let remote = a.export_sync_bundle().unwrap();
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(
            &MergeBase::new(),
            &local,
            &remote,
            &pks(&b, &[&local, &remote]),
        );
        assert!(outcome.conflicts.is_empty());
        b.import_sync_bundle(&outcome.bundle).unwrap();
        let ids: Vec<String> = provider_names(&b).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec!["p1", "p2"]);
    }

    fn tombstones(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT row_key FROM sync_row_meta WHERE deleted != 0 ORDER BY row_key")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn age_tombstones(db: &Database, now: i64, age_ms: i64) {
        db.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE sync_row_meta SET updated_at = ?1 WHERE deleted != 0",
                [now - age_ms],
            )
            .unwrap();
    }

    fn prune(db: &Database, now: i64) -> usize {
        prune_tombstones(&db.conn.lock().unwrap(), now).unwrap()
    }

    fn now() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    fn ids(db: &Database) -> Vec<String> {
        provider_names(db).into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn pruned_tombstones_never_resurrect_rows_on_merge() {
        let (a, b, base) = two_devices();
        a.set_sync_merge_base("remote", &base).unwrap();
        b.set_sync_merge_base("remote", &base).unwrap();
        let p3 = json!(["p3", "claude"]).to_string();

        // A deletes p3 long ago but has not uploaded since: its base still
        // lists the row, so the tombstone stays.
        exec(&a, "DELETE FROM providers WHERE id = 'p3';");
        age_tombstones(&a, now(), TOMBSTONE_HORIZON_MS + DAY_MS);
        assert_eq!(prune(&a, now()), 0);
        assert_eq!(tombstones(&a), vec![p3.clone()]);

        // A uploads: the new base no longer lists p3 and the tombstone is
        // pruned when the base is stored.
        let first = a.export_sync_bundle().unwrap();
        a.set_sync_merge_base("remote", &base_of(&first, &pks(&a, &[&first])))
            .unwrap();
        assert!(tombstones(&a).is_empty());

        // A later upload carries no tombstone; B, which synced p3 before,
        // still deletes it through its base and does not bring it back.
        exec(&a, "UPDATE providers SET name = 'One (A)' WHERE id = 'p1';");
        let remote = a.export_sync_bundle().unwrap();
        assert!(!meta_of(&remote).contains_key(&("providers".to_string(), p3.clone())));
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&b, &[&local, &remote]));
        assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
        b.import_sync_bundle(&outcome.bundle).unwrap();
        assert_eq!(ids(&b), vec!["p1", "p2"]);

        // B's next upload merged back into A does not resurrect it either.
        let b_snapshot = b.export_sync_bundle().unwrap();
        let a_local = a.export_sync_bundle().unwrap();
        let a_base = base_of(&remote, &pks(&a, &[&remote]));
        let back = merge(
            &a_base,
            &a_local,
            &b_snapshot,
            &pks(&a, &[&a_local, &b_snapshot]),
        );
        a.import_sync_bundle(&back.bundle).unwrap();
        assert_eq!(ids(&a), vec!["p1", "p2"]);
    }

    #[test]
    fn young_tombstones_still_delete_rows_on_devices_without_a_base() {
        let (a, b, _) = two_devices();
        exec(&a, "DELETE FROM providers WHERE id = 'p3';");
        let first = a.export_sync_bundle().unwrap();
        a.set_sync_merge_base("remote", &base_of(&first, &pks(&a, &[&first])))
            .unwrap();
        // Inside the horizon the tombstone is kept although A's base passed
        // it, so a device without a base (B here) still learns the deletion.
        assert_eq!(prune(&a, now() + TOMBSTONE_HORIZON_MS - DAY_MS), 0);
        assert_eq!(tombstones(&a).len(), 1);
        let remote = a.export_sync_bundle().unwrap();
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(
            &MergeBase::new(),
            &local,
            &remote,
            &pks(&b, &[&local, &remote]),
        );
        b.import_sync_bundle(&outcome.bundle).unwrap();
        assert_eq!(ids(&b), vec!["p1", "p2"]);
    }

    #[test]
    fn without_any_base_only_the_conservative_age_prunes() {
        let db = Database::memory().unwrap();
        exec(
            &db,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p1', 'claude', 'One', '{}');
             DELETE FROM providers WHERE id = 'p1';",
        );
        let t = now();
        age_tombstones(&db, t, TOMBSTONE_HORIZON_MS + DAY_MS);
        assert_eq!(
            prune(&db, t),
            0,
            "no base: the short horizon does not apply"
        );
        age_tombstones(&db, t, TOMBSTONE_HORIZON_NO_BASE_MS + DAY_MS);
        assert_eq!(prune(&db, t), 1);
        assert!(tombstones(&db).is_empty());
        // Live rows' metadata is never pruned.
        exec(
            &db,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p2', 'claude', 'Two', '{}');
             UPDATE sync_row_meta SET updated_at = 0;",
        );
        assert_eq!(prune(&db, t), 0);
    }

    fn current(db: &Database) -> Option<String> {
        db.get_current_provider("claude").unwrap()
    }

    /// CCS-905: two devices that each switched providers merge both ways
    /// without a conflict and keep their own current provider.
    #[test]
    #[serial_test::serial]
    fn provider_switches_on_two_devices_do_not_conflict() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        // Both devices on the fully migrated schema (an import migrates).
        let a = Database::memory().unwrap();
        Database::apply_schema_migrations_on_conn(&a.conn.lock().unwrap()).unwrap();
        exec(
            &a,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES
               ('p1', 'claude', 'One', '{}'), ('p2', 'claude', 'Two', '{}'),
               ('p3', 'claude', 'Three', '{}');",
        );
        let snapshot = a.export_sync_bundle().unwrap();
        let b = Database::memory().unwrap();
        b.import_sync_bundle(&snapshot).unwrap();
        let base = base_of(&snapshot, &pks(&a, &[&snapshot]));
        a.set_current_provider("claude", "p1").unwrap();
        b.set_current_provider("claude", "p2").unwrap();

        let remote = a.export_sync_bundle().unwrap();
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&b, &[&local, &remote]));
        assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
        assert!(outcome.local_changed.is_empty());
        b.import_sync_bundle(&outcome.bundle).unwrap();
        assert_eq!(current(&b).as_deref(), Some("p2"));

        let remote = b.export_sync_bundle().unwrap();
        let local = a.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&a, &[&local, &remote]));
        assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
        a.import_sync_bundle(&outcome.bundle).unwrap();
        assert_eq!(current(&a).as_deref(), Some("p1"));
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    fn meta_at(db: &Database, table: &str, key: &str) -> Option<i64> {
        db.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT updated_at FROM sync_row_meta WHERE tbl = ?1 AND row_key = ?2",
                [table, key],
                |r| r.get(0),
            )
            .ok()
    }

    /// CCS-905 / CCS-909: only changes to synced values touch the metadata.
    #[test]
    fn unchanged_or_device_local_writes_leave_row_meta_alone() {
        let db = Database::memory().unwrap();
        exec(
            &db,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES
               ('p1', 'claude', 'One', '{}'), ('p2', 'claude', 'Two', '{}');",
        );
        let p1 = json!(["p1", "claude"]).to_string();
        exec(&db, "UPDATE sync_row_meta SET updated_at = 1;");

        exec(
            &db,
            "UPDATE providers SET name = name, settings_config = settings_config;",
        );
        db.set_current_provider("claude", "p1").unwrap();
        db.set_current_provider("claude", "p2").unwrap();
        exec(
            &db,
            "UPDATE providers SET is_current = 0 WHERE app_type = 'claude';",
        );
        assert_eq!(meta_at(&db, "providers", &p1), Some(1));

        exec(
            &db,
            "UPDATE providers SET name = 'Renamed' WHERE id = 'p1';",
        );
        assert!(meta_at(&db, "providers", &p1).unwrap() > 1);

        // Device-local settings keys are not sync changes; synced ones are.
        db.set_setting("quick_switch_recent", "{}").unwrap();
        db.set_setting("claude_desktop_gateway_token", "t").unwrap();
        assert_eq!(
            meta_at(&db, "settings", &json!(["quick_switch_recent"]).to_string()),
            None
        );
        assert_eq!(
            meta_at(
                &db,
                "settings",
                &json!(["claude_desktop_gateway_token"]).to_string()
            ),
            None
        );
        db.set_setting("log_config", "{}").unwrap();
        assert!(meta_at(&db, "settings", &json!(["log_config"]).to_string()).is_some());
    }

    /// A base as stored before CCS-905: hashes over every column.
    fn legacy_base(bundle: &SyncBundle, pks: &BTreeMap<String, Vec<String>>) -> MergeBase {
        let mut base = MergeBase::new();
        for (table, (_, data)) in tables_of(bundle) {
            let Some(pk) = pks.get(&table).filter(|pk| !pk.is_empty()) else {
                continue;
            };
            let rows = base.entry(table).or_default();
            for row in &data.rows {
                if let Some(key) = row_key(&data.columns, row, pk) {
                    rows.insert(key, legacy_row_hash(&data.columns, row, &BTreeMap::new()));
                }
            }
        }
        base
    }

    /// CCS-905 upgrade: the first merge against a base written by an older
    /// version re-hashes it instead of reporting every provider.
    #[test]
    #[serial_test::serial]
    fn base_from_before_the_upgrade_is_rehashed_not_conflicting() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let a = Database::memory().unwrap();
        exec(
            &a,
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES
               ('p1', 'claude', 'One', '{}'), ('p2', 'claude', 'Two', '{}'),
               ('p3', 'claude', 'Three', '{}');",
        );
        a.set_current_provider("claude", "p1").unwrap();
        let snapshot = a.export_sync_bundle().unwrap();
        let b = Database::memory().unwrap();
        b.import_sync_bundle(&snapshot).unwrap();
        let base = legacy_base(&snapshot, &pks(&a, &[&snapshot]));
        assert_ne!(base, base_of(&snapshot, &pks(&a, &[&snapshot])));

        // After the upgrade: A switches and renames p3, B switches.
        a.set_current_provider("claude", "p2").unwrap();
        exec(
            &a,
            "UPDATE providers SET name = 'Three (A)' WHERE id = 'p3';",
        );
        b.set_current_provider("claude", "p3").unwrap();
        let remote = a.export_sync_bundle().unwrap();
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&b, &[&local, &remote]));
        assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
        assert!(outcome.local_changed.is_empty());
        assert!(outcome.remote_changed.contains("providers"));
        b.import_sync_bundle(&outcome.bundle).unwrap();
        assert_eq!(current(&b).as_deref(), Some("p3"));
        assert!(provider_names(&b).contains(&("p3".into(), "Three (A)".into())));

        // A real edit on both sides is still a conflict under a legacy base.
        exec(
            &b,
            "UPDATE providers SET name = 'Three (B)' WHERE id = 'p3';",
        );
        let local = b.export_sync_bundle().unwrap();
        let outcome = merge(&base, &local, &remote, &pks(&b, &[&local, &remote]));
        assert_eq!(outcome.conflicts.len(), 1);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    #[test]
    fn triggers_record_updates_and_tombstones_but_not_imports() {
        let (a, b, _) = two_devices();
        let meta = |db: &Database, key: &str| -> Option<(i64, String, i64)> {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT updated_at, device_id, deleted FROM sync_row_meta WHERE tbl = 'providers' AND row_key = ?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok()
        };
        let p1 = json!(["p1", "claude"]).to_string();
        let (inserted_at, device_a, deleted) = meta(&a, &p1).unwrap();
        assert!(inserted_at > 0 && !device_a.is_empty() && deleted == 0);
        // The import on B carried A's metadata instead of writing its own.
        assert_eq!(meta(&b, &p1).unwrap().1, device_a);

        exec(&b, "DELETE FROM providers WHERE id = 'p1';");
        let (_, device_b, deleted) = meta(&b, &p1).unwrap();
        assert_eq!(deleted, 1);
        assert_ne!(device_b, device_a, "each device has its own id");
    }
}

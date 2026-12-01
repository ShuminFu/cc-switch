//! Record-level view of the synced tables (TS-01, reused by TS-03/TS-04).
//!
//! A *record* is one logical item — a provider with its custom endpoints, an
//! MCP server or skill with its per-app enablement rows, a prompt, a profile,
//! a skill repo or a settings row — serialized to canonical JSON and hashed.
//! Records are read generically from SQLite (`PRAGMA table_info`), so new
//! columns are picked up without touching this module, and written back with
//! an UPSERT restricted to the columns the local schema has.
//!
//! The `sync_changelog` table (schema v22) keeps, per record, the hash of its
//! current local content, the hash at the last successful sync (`base_hash`)
//! and when / on which device it last changed. Comparing local, remote and
//! base hashes gives a three-way merge per record.

use std::collections::{BTreeMap, HashMap};

use base64::Engine;
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::database::Database;
use crate::error::AppError;

/// A child table whose rows belong to a parent record.
pub(crate) struct ChildSpec {
    pub table: &'static str,
    /// (child column, parent column)
    pub link: &'static [(&'static str, &'static str)],
    /// Extra equality filter on the child table.
    pub filter: Option<(&'static str, &'static str)>,
    /// Columns that are not part of the record (e.g. AUTOINCREMENT ids).
    pub ignore: &'static [&'static str],
}

pub(crate) struct KindSpec {
    pub kind: &'static str,
    pub table: &'static str,
    pub keys: &'static [&'static str],
    /// Device-local columns: not hashed, not overwritten by a merge.
    pub ignore: &'static [&'static str],
    pub children: &'static [ChildSpec],
    /// Rows whose first key starts with one of these prefixes stay local.
    pub local_prefixes: &'static [&'static str],
}

const ENABLEMENT_LINK: &[(&str, &str)] = &[("resource_id", "id")];

pub(crate) const KINDS: &[KindSpec] = &[
    KindSpec {
        kind: "provider",
        table: "providers",
        keys: &["app_type", "id"],
        ignore: &["is_current"],
        children: &[ChildSpec {
            table: "provider_endpoints",
            link: &[("provider_id", "id"), ("app_type", "app_type")],
            filter: None,
            ignore: &["id"],
        }],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "mcp",
        table: "mcp_servers",
        keys: &["id"],
        ignore: &[],
        children: &[ChildSpec {
            table: "resource_app_enablement",
            link: ENABLEMENT_LINK,
            filter: Some(("resource_type", "mcp")),
            ignore: &[],
        }],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "skill",
        table: "skills",
        keys: &["id"],
        ignore: &[],
        children: &[ChildSpec {
            table: "resource_app_enablement",
            link: ENABLEMENT_LINK,
            filter: Some(("resource_type", "skill")),
            ignore: &[],
        }],
        local_prefixes: &[],
    },
    // AG-06 / AG-07: subagent and slash-command libraries.
    KindSpec {
        kind: "agent",
        table: "subagents",
        keys: &["id"],
        ignore: &[],
        children: &[ChildSpec {
            table: "resource_app_enablement",
            link: ENABLEMENT_LINK,
            filter: Some(("resource_type", "agent")),
            ignore: &[],
        }],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "command",
        table: "slash_commands",
        keys: &["id"],
        ignore: &[],
        children: &[ChildSpec {
            table: "resource_app_enablement",
            link: ENABLEMENT_LINK,
            filter: Some(("resource_type", "command")),
            ignore: &[],
        }],
        local_prefixes: &[],
    },
    // CL-01: routing rules (with their RT-05 project/session conditions).
    KindSpec {
        kind: "routing_rule",
        table: "routing_rules",
        keys: &["id"],
        ignore: &[],
        children: &[],
        local_prefixes: &[],
    },
    // CL-01: proxy request/response hooks (PX-10), one per provider. The
    // live-config overlay (ADR-0015) is a file and stays on the device.
    KindSpec {
        kind: "provider_hook",
        table: "provider_hooks",
        keys: &["app_type", "provider_id"],
        ignore: &[],
        children: &[],
        local_prefixes: &[],
    },
    // CL-01: prompt edit history. Versions never change once written; the
    // content-derived `uid` (v31) is the same on every device, `id` is only
    // a local row id.
    KindSpec {
        kind: "prompt_version",
        table: "prompt_versions",
        keys: &["uid"],
        ignore: &["id"],
        children: &[],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "prompt",
        table: "prompts",
        keys: &["app_type", "id"],
        ignore: &[],
        children: &[],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "profile",
        table: "profiles",
        keys: &["id"],
        ignore: &[],
        children: &[],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "skill_repo",
        table: "skill_repos",
        keys: &["owner", "name"],
        ignore: &[],
        children: &[],
        local_prefixes: &[],
    },
    KindSpec {
        kind: "setting",
        table: "settings",
        keys: &["key"],
        ignore: &[],
        children: &[],
        // Proxy takeover flags describe this machine's live configs.
        local_prefixes: &["proxy_takeover_"],
    },
];

pub(crate) fn spec(kind: &str) -> Option<&'static KindSpec> {
    KINDS.iter().find(|k| k.kind == kind)
}

/// One record with its canonical content.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Record {
    pub key: String,
    pub kind: &'static str,
    /// Column values (sorted), plus `_children` → table → sorted rows.
    pub data: Map<String, Value>,
    pub hash: String,
}

impl Record {
    /// Human-readable name (the `name` column, else the key).
    pub fn label(&self) -> String {
        self.data
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.key.clone())
    }

    pub fn str_field(&self, col: &str) -> Option<&str> {
        self.data.get(col).and_then(Value::as_str)
    }
}

pub(crate) type Records = BTreeMap<String, Record>;

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

fn escape_key_part(s: &str) -> String {
    s.replace('%', "%25").replace('/', "%2F")
}

fn key_part(v: &Value) -> String {
    match v {
        Value::String(s) => escape_key_part(s),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub(crate) fn record_key(kind: &str, parts: &[String]) -> String {
    format!("{kind}:{}", parts.join("/"))
}

pub(crate) fn kind_of_key(key: &str) -> &str {
    key.split(':').next().unwrap_or("")
}

fn sql_to_json(v: SqlValue) -> Value {
    match v {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(i) => Value::from(i),
        SqlValue::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        SqlValue::Text(s) => Value::String(s),
        SqlValue::Blob(b) => {
            let mut m = Map::new();
            m.insert(
                "$blob".into(),
                Value::String(base64::engine::general_purpose::STANDARD.encode(b)),
            );
            Value::Object(m)
        }
    }
}

fn json_to_sql(v: &Value) -> SqlValue {
    match v {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(SqlValue::Integer)
            .or_else(|| n.as_f64().map(SqlValue::Real))
            .unwrap_or(SqlValue::Null),
        Value::String(s) => SqlValue::Text(s.clone()),
        Value::Object(m) => match m.get("$blob").and_then(Value::as_str) {
            Some(b64) => SqlValue::Blob(
                base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .unwrap_or_default(),
            ),
            None => SqlValue::Text(v.to_string()),
        },
        Value::Array(_) => SqlValue::Text(v.to_string()),
    }
}

pub(crate) fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\")"))
        .map_err(db_err)?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(cols)
}

fn read_rows(
    conn: &Connection,
    table: &str,
    ignore: &[&str],
    filter: &[(String, SqlValue)],
) -> Result<Vec<Map<String, Value>>, AppError> {
    let cols: Vec<String> = table_columns(conn, table)?
        .into_iter()
        .filter(|c| !ignore.contains(&c.as_str()))
        .collect();
    if cols.is_empty() {
        return Ok(Vec::new());
    }
    let select = cols
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let mut sql = format!("SELECT {select} FROM \"{table}\"");
    if !filter.is_empty() {
        let w = filter
            .iter()
            .enumerate()
            .map(|(i, (c, _))| format!("\"{c}\" = ?{}", i + 1))
            .collect::<Vec<_>>()
            .join(" AND ");
        sql.push_str(&format!(" WHERE {w}"));
    }
    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let params: Vec<&SqlValue> = filter.iter().map(|(_, v)| v).collect();
    let mut rows = stmt
        .query(rusqlite::params_from_iter(params))
        .map_err(db_err)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(db_err)? {
        // Sorted keys give a canonical serialization.
        let mut sorted = BTreeMap::new();
        for (i, c) in cols.iter().enumerate() {
            sorted.insert(
                c.clone(),
                sql_to_json(row.get::<_, SqlValue>(i).map_err(db_err)?),
            );
        }
        out.push(sorted.into_iter().collect());
    }
    Ok(out)
}

fn hash_data(kind: &str, data: &Map<String, Value>) -> String {
    let text = format!("{kind}\n{}", Value::Object(data.clone()));
    super::sync_protocol::sha256_hex(text.as_bytes())
}

fn build_record(
    conn: &Connection,
    spec: &'static KindSpec,
    mut data: Map<String, Value>,
) -> Result<Option<Record>, AppError> {
    let parts: Vec<String> = spec
        .keys
        .iter()
        .map(|k| key_part(data.get(*k).unwrap_or(&Value::Null)))
        .collect();
    if let Some(first) = spec.keys.first().and_then(|k| data.get(*k)?.as_str()) {
        if spec.local_prefixes.iter().any(|p| first.starts_with(p)) {
            return Ok(None);
        }
    }
    if !spec.children.is_empty() {
        let mut children = Map::new();
        for child in spec.children {
            if !Database::table_exists(conn, child.table)? {
                continue;
            }
            let mut filter: Vec<(String, SqlValue)> = child
                .link
                .iter()
                .map(|(c, p)| {
                    (
                        c.to_string(),
                        json_to_sql(data.get(*p).unwrap_or(&Value::Null)),
                    )
                })
                .collect();
            if let Some((c, v)) = child.filter {
                filter.push((c.to_string(), SqlValue::Text(v.to_string())));
            }
            let mut ignore: Vec<&str> = child.ignore.to_vec();
            ignore.extend(child.link.iter().map(|(c, _)| *c));
            if let Some((c, _)) = child.filter {
                ignore.push(c);
            }
            let mut rows = read_rows(conn, child.table, &ignore, &filter)?;
            rows.sort_by_key(|r| Value::Object(r.clone()).to_string());
            children.insert(
                child.table.to_string(),
                Value::Array(rows.into_iter().map(Value::Object).collect()),
            );
        }
        data.insert("_children".into(), Value::Object(children));
    }
    let hash = hash_data(spec.kind, &data);
    Ok(Some(Record {
        key: record_key(spec.kind, &parts),
        kind: spec.kind,
        data,
        hash,
    }))
}

/// Every record on `conn`. Secrets are taken as stored on `conn` (callers
/// pass a revealed snapshot so hashes match across devices).
pub(crate) fn extract_records(conn: &Connection) -> Result<Records, AppError> {
    let mut out = Records::new();
    for spec in KINDS {
        if !Database::table_exists(conn, spec.table)? {
            continue;
        }
        for row in read_rows(conn, spec.table, spec.ignore, &[])? {
            if let Some(rec) = build_record(conn, spec, row)? {
                out.insert(rec.key.clone(), rec);
            }
        }
    }
    Ok(out)
}

/// Records of the local database with keychain references resolved.
pub(crate) fn local_records(db: &Database) -> Result<Records, AppError> {
    let snapshot = db.snapshot_to_memory()?;
    // Same pipeline as `records_from_sql`, so both sides see the same
    // columns (a no-op on an up-to-date database).
    Database::create_tables_on_conn(&snapshot)?;
    Database::apply_schema_migrations_on_conn(&snapshot)?;
    Database::reveal_secrets_on_conn(&snapshot)?;
    extract_records(&snapshot)
}

/// Records of a CC Switch SQL export (e.g. a downloaded `db.sql`).
pub(crate) fn records_from_sql(sql: &str) -> Result<Records, AppError> {
    let conn = Connection::open_in_memory().map_err(db_err)?;
    conn.execute_batch(sql.trim_start_matches('\u{feff}'))
        .map_err(|e| AppError::Database(format!("load remote snapshot: {e}")))?;
    Database::create_tables_on_conn(&conn)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    extract_records(&conn)
}

// ─── Writing ─────────────────────────────────────────────────

fn upsert_row(
    conn: &Connection,
    table: &str,
    keys: &[&str],
    row: &Map<String, Value>,
    local_cols: &[String],
) -> Result<(), AppError> {
    let cols: Vec<&String> = local_cols.iter().filter(|c| row.contains_key(*c)).collect();
    if cols.is_empty() {
        return Ok(());
    }
    let names = cols
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let placeholders = (1..=cols.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let updates: Vec<String> = cols
        .iter()
        .filter(|c| !keys.contains(&c.as_str()))
        .map(|c| format!("\"{c}\" = excluded.\"{c}\""))
        .collect();
    let conflict = if keys.is_empty() {
        String::new()
    } else if updates.is_empty() {
        format!(
            " ON CONFLICT({}) DO NOTHING",
            keys.iter()
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )
    } else {
        format!(
            " ON CONFLICT({}) DO UPDATE SET {}",
            keys.iter()
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(", "),
            updates.join(", ")
        )
    };
    let values: Vec<SqlValue> = cols.iter().map(|c| json_to_sql(&row[c.as_str()])).collect();
    conn.execute(
        &format!("INSERT INTO \"{table}\" ({names}) VALUES ({placeholders}){conflict}"),
        rusqlite::params_from_iter(values.iter()),
    )
    .map_err(|e| AppError::Database(format!("write {table}: {e}")))?;
    Ok(())
}

fn delete_children(
    conn: &Connection,
    child: &ChildSpec,
    parent: &Map<String, Value>,
) -> Result<(), AppError> {
    if !Database::table_exists(conn, child.table)? {
        return Ok(());
    }
    let mut conds = Vec::new();
    let mut values = Vec::new();
    for (c, p) in child.link {
        values.push(json_to_sql(parent.get(*p).unwrap_or(&Value::Null)));
        conds.push(format!("\"{c}\" = ?{}", values.len()));
    }
    if let Some((c, v)) = child.filter {
        values.push(SqlValue::Text(v.to_string()));
        conds.push(format!("\"{c}\" = ?{}", values.len()));
    }
    conn.execute(
        &format!(
            "DELETE FROM \"{}\" WHERE {}",
            child.table,
            conds.join(" AND ")
        ),
        rusqlite::params_from_iter(values.iter()),
    )
    .map_err(db_err)?;
    Ok(())
}

/// Insert or update `rec` (and replace its child rows) on `conn`.
/// Device-local columns keep their local value.
pub(crate) fn upsert_record(conn: &Connection, rec: &Record) -> Result<(), AppError> {
    let spec = spec(rec.kind)
        .ok_or_else(|| AppError::InvalidInput(format!("unknown record kind {}", rec.kind)))?;
    let cols = table_columns(conn, spec.table)?;
    upsert_row(conn, spec.table, spec.keys, &rec.data, &cols)?;
    let children = rec.data.get("_children").and_then(Value::as_object);
    for child in spec.children {
        if !Database::table_exists(conn, child.table)? {
            continue;
        }
        delete_children(conn, child, &rec.data)?;
        let Some(rows) = children
            .and_then(|c| c.get(child.table))
            .and_then(Value::as_array)
        else {
            continue;
        };
        let child_cols = table_columns(conn, child.table)?;
        for row in rows.iter().filter_map(Value::as_object) {
            let mut full = row.clone();
            for (c, p) in child.link {
                full.insert(
                    c.to_string(),
                    rec.data.get(*p).cloned().unwrap_or(Value::Null),
                );
            }
            if let Some((c, v)) = child.filter {
                full.insert(c.to_string(), Value::String(v.to_string()));
            }
            upsert_row(conn, child.table, &[], &full, &child_cols)?;
        }
    }
    Ok(())
}

/// Delete the record described by `rec` (its key columns) and its children.
pub(crate) fn delete_record(conn: &Connection, rec: &Record) -> Result<(), AppError> {
    let spec = spec(rec.kind)
        .ok_or_else(|| AppError::InvalidInput(format!("unknown record kind {}", rec.kind)))?;
    for child in spec.children {
        delete_children(conn, child, &rec.data)?;
    }
    let mut conds = Vec::new();
    let mut values = Vec::new();
    for k in spec.keys {
        values.push(json_to_sql(rec.data.get(*k).unwrap_or(&Value::Null)));
        conds.push(format!("\"{k}\" = ?{}", values.len()));
    }
    conn.execute(
        &format!(
            "DELETE FROM \"{}\" WHERE {}",
            spec.table,
            conds.join(" AND ")
        ),
        rusqlite::params_from_iter(values.iter()),
    )
    .map_err(db_err)?;
    Ok(())
}

/// Rebuild a record from stored JSON (git export, team bundles).
pub(crate) fn record_from_data(kind: &str, data: Map<String, Value>) -> Result<Record, AppError> {
    let spec =
        spec(kind).ok_or_else(|| AppError::InvalidInput(format!("unknown record kind {kind}")))?;
    for k in spec.keys {
        if !data.contains_key(*k) {
            return Err(AppError::InvalidInput(format!(
                "{kind} record is missing key column {k}"
            )));
        }
    }
    let parts: Vec<String> = spec
        .keys
        .iter()
        .map(|k| key_part(data.get(*k).unwrap_or(&Value::Null)))
        .collect();
    let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
    for (k, v) in data {
        if spec.ignore.contains(&k.as_str()) {
            continue;
        }
        sorted.insert(k, v);
    }
    let data: Map<String, Value> = sorted.into_iter().collect();
    let hash = hash_data(spec.kind, &data);
    Ok(Record {
        key: record_key(spec.kind, &parts),
        kind: spec.kind,
        data,
        hash,
    })
}

// ─── Change log ──────────────────────────────────────────────

/// Change-log row of one record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangeEntry {
    pub content_hash: Option<String>,
    pub base_hash: Option<String>,
    pub updated_at: i64,
    pub device_id: String,
}

impl ChangeEntry {
    pub fn unsynced(&self) -> bool {
        self.content_hash != self.base_hash
    }
}

pub(crate) fn read_changelog(conn: &Connection) -> Result<HashMap<String, ChangeEntry>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT record_key, content_hash, base_hash, updated_at, device_id FROM sync_changelog",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                ChangeEntry {
                    content_hash: r.get(1)?,
                    base_hash: r.get(2)?,
                    updated_at: r.get(3)?,
                    device_id: r.get(4)?,
                },
            ))
        })
        .map_err(db_err)?
        .collect::<Result<HashMap<_, _>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn write_entry(conn: &Connection, key: &str, e: &ChangeEntry) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO sync_changelog (record_key, kind, content_hash, base_hash, updated_at, device_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(record_key) DO UPDATE SET content_hash = excluded.content_hash,
           base_hash = excluded.base_hash, updated_at = excluded.updated_at,
           device_id = excluded.device_id",
        params![
            key,
            kind_of_key(key),
            e.content_hash,
            e.base_hash,
            e.updated_at,
            e.device_id
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Bring `log` up to date with `records` (the current local content): new
/// or changed records are stamped with `now` and this device, vanished
/// records become tombstones. Returns the keys whose entry changed. Pure, so
/// the sync property tests (QA-02) run the same rules without a database.
pub(crate) fn refresh_log(
    log: &mut HashMap<String, ChangeEntry>,
    records: &Records,
    device_id: &str,
    now: i64,
) -> Vec<String> {
    let mut changed = Vec::new();
    for (key, rec) in records {
        let entry = log.entry(key.clone()).or_insert_with(|| ChangeEntry {
            content_hash: None,
            base_hash: None,
            updated_at: now,
            device_id: device_id.to_string(),
        });
        if entry.content_hash.as_deref() != Some(rec.hash.as_str()) {
            entry.content_hash = Some(rec.hash.clone());
            entry.updated_at = now;
            entry.device_id = device_id.to_string();
            changed.push(key.clone());
        }
    }
    for (key, entry) in log.iter_mut() {
        if entry.content_hash.is_some() && !records.contains_key(key) {
            entry.content_hash = None;
            entry.updated_at = now;
            entry.device_id = device_id.to_string();
            changed.push(key.clone());
        }
    }
    changed
}

/// [`refresh_log`] on the `sync_changelog` table. Returns the updated log.
pub(crate) fn refresh_changelog(
    conn: &Connection,
    records: &Records,
    device_id: &str,
    now: i64,
) -> Result<HashMap<String, ChangeEntry>, AppError> {
    let mut log = read_changelog(conn)?;
    for key in refresh_log(&mut log, records, device_id, now) {
        write_entry(conn, &key, &log[&key])?;
    }
    Ok(log)
}

/// Refresh the change log of `db` and count records changed since the last
/// successful sync (TS-02 "local unsynced changes").
pub(crate) fn unsynced_changes(db: &Database, device_id: &str) -> Result<usize, AppError> {
    let records = local_records(db)?;
    let conn = crate::database::lock_conn!(db.conn);
    let log = refresh_changelog(
        &conn,
        &records,
        device_id,
        chrono::Utc::now().timestamp_millis(),
    )?;
    Ok(log.values().filter(|e| e.unsynced()).count())
}

/// Record that local and remote agree on every record (after a full upload
/// or download): `base_hash := content_hash`, tombstones are dropped.
pub(crate) fn mark_all_synced(db: &Database, device_id: &str) -> Result<(), AppError> {
    let records = local_records(db)?;
    let conn = crate::database::lock_conn!(db.conn);
    refresh_changelog(
        &conn,
        &records,
        device_id,
        chrono::Utc::now().timestamp_millis(),
    )?;
    conn.execute_batch(
        "UPDATE sync_changelog SET base_hash = content_hash;
         DELETE FROM sync_changelog WHERE content_hash IS NULL;",
    )
    .map_err(db_err)?;
    Ok(())
}

/// Set the change-log state of single records after a merge.
pub(crate) fn set_entries(
    conn: &Connection,
    entries: &[(String, ChangeEntry)],
) -> Result<(), AppError> {
    for (key, e) in entries {
        if e.content_hash.is_none() && e.base_hash.is_none() {
            conn.execute(
                "DELETE FROM sync_changelog WHERE record_key = ?1",
                params![key],
            )
            .map_err(db_err)?;
        } else {
            write_entry(conn, key, e)?;
        }
    }
    Ok(())
}

// ─── Secret masking for display ──────────────────────────────

/// Mask a value for display: JSON text columns get their secret fields
/// replaced by `••••`.
pub(crate) fn display_value(col: &str, v: &Value) -> String {
    let text = match v {
        Value::String(s) => {
            if let Ok(mut parsed) = serde_json::from_str::<Value>(s) {
                if parsed.is_object() || parsed.is_array() {
                    mask_secrets(&mut parsed);
                    parsed.to_string()
                } else {
                    s.clone()
                }
            } else if crate::secrets::is_secret_key(col) {
                "••••".to_string()
            } else {
                s.clone()
            }
        }
        other => other.to_string(),
    };
    if text.chars().count() > 300 {
        let cut: String = text.chars().take(300).collect();
        format!("{cut}…")
    } else {
        text
    }
}

pub(crate) fn mask_secrets(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                match val {
                    Value::String(s) if crate::secrets::is_secret_key(k) && !s.is_empty() => {
                        *s = "••••".into();
                    }
                    _ => mask_secrets(val),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(mask_secrets),
        _ => {}
    }
}

/// Columns whose values differ between two records (masked for display).
pub(crate) fn changed_fields(
    local: Option<&Record>,
    remote: Option<&Record>,
) -> Vec<(String, Option<String>, Option<String>)> {
    let empty = Map::new();
    let l = local.map(|r| &r.data).unwrap_or(&empty);
    let r = remote.map(|r| &r.data).unwrap_or(&empty);
    let mut cols: Vec<&String> = l.keys().chain(r.keys()).collect();
    cols.sort();
    cols.dedup();
    cols.into_iter()
        .filter(|c| l.get(*c) != r.get(*c))
        .map(|c| {
            (
                c.clone(),
                l.get(c).map(|v| display_value(c, v)),
                r.get(c).map(|v| display_value(c, v)),
            )
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::provider::Provider;
    use serde_json::json;

    pub(crate) fn add_provider(db: &Database, app: &str, id: &str, name: &str, key: &str) {
        let p = Provider::with_id(
            id.into(),
            name.into(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": key, "ANTHROPIC_BASE_URL": "https://x"}}),
            None,
        );
        db.save_provider(app, &p).unwrap();
    }

    #[test]
    fn extraction_is_canonical_and_ignores_device_local_columns() {
        let a = Database::memory().unwrap();
        let b = Database::memory().unwrap();
        add_provider(&a, "claude", "p1", "One", "sk-1");
        add_provider(&b, "claude", "p1", "One", "sk-1");
        a.set_current_provider("claude", "p1").unwrap();
        let ra = local_records(&a).unwrap();
        let rb = local_records(&b).unwrap();
        let key = "provider:claude/p1";
        assert_eq!(ra[key].hash, rb[key].hash, "is_current is device-local");
        assert_eq!(ra[key].label(), "One");
    }

    #[test]
    fn upsert_and_delete_round_trip_with_children() {
        let a = Database::memory().unwrap();
        let b = Database::memory().unwrap();
        add_provider(&a, "claude", "p1", "One", "sk-1");
        a.add_custom_endpoint("claude", "p1", "https://mirror.example")
            .unwrap();
        let rec = local_records(&a).unwrap()["provider:claude/p1"].clone();
        {
            let conn = b.conn.lock().unwrap();
            upsert_record(&conn, &rec).unwrap();
        }
        let rb = local_records(&b).unwrap();
        assert_eq!(rb["provider:claude/p1"], rec);
        // Updating keeps is_current.
        b.set_current_provider("claude", "p1").unwrap();
        {
            let conn = b.conn.lock().unwrap();
            upsert_record(&conn, &rec).unwrap();
        }
        assert_eq!(
            b.get_current_provider("claude").unwrap().as_deref(),
            Some("p1")
        );
        {
            let conn = b.conn.lock().unwrap();
            delete_record(&conn, &rec).unwrap();
        }
        assert!(!local_records(&b)
            .unwrap()
            .contains_key("provider:claude/p1"));
        let conn = b.conn.lock().unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_endpoints", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn changelog_tracks_edits_and_deletions() {
        let db = Database::memory().unwrap();
        add_provider(&db, "claude", "p1", "One", "sk-1");
        assert!(unsynced_changes(&db, "dev-a").unwrap() > 0);
        mark_all_synced(&db, "dev-a").unwrap();
        assert_eq!(unsynced_changes(&db, "dev-a").unwrap(), 0);
        add_provider(&db, "claude", "p1", "One renamed", "sk-1");
        assert_eq!(unsynced_changes(&db, "dev-a").unwrap(), 1);
        db.delete_provider("claude", "p1").unwrap();
        assert_eq!(unsynced_changes(&db, "dev-a").unwrap(), 1);
        let conn = db.conn.lock().unwrap();
        let log = read_changelog(&conn).unwrap();
        let e = &log["provider:claude/p1"];
        assert!(e.content_hash.is_none() && e.base_hash.is_some());
        assert_eq!(e.device_id, "dev-a");
    }

    #[test]
    fn sql_export_yields_the_same_records() {
        let db = Database::memory().unwrap();
        add_provider(&db, "claude", "p1", "One", "sk-1");
        let sql = db.export_sql_string_for_sync().unwrap();
        let from_sql = records_from_sql(&sql).unwrap();
        let local = local_records(&db).unwrap();
        assert_eq!(from_sql["provider:claude/p1"], local["provider:claude/p1"]);
    }

    #[test]
    fn display_masks_secrets() {
        let v = json!(r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-secret","X":"y"}}"#);
        let shown = display_value("settings_config", &v);
        assert!(!shown.contains("sk-secret"));
        assert!(shown.contains("\"X\":\"y\""));
    }
}

//! Schema equivalence: a database upgraded through the migration chain must end up with the
//! same tables, columns, indexes and foreign keys as a freshly created one.
//!
//! `create_tables_on_conn` (fresh DDL) and the `migrate_*` steps (ALTERs on old databases)
//! are separate code paths. A column added only to the CREATE, a changed default or a
//! missing index would only affect upgraded users; this test catches that drift.

use super::tests::{LEGACY_SCHEMA_SQL, V3_8_SCHEMA_V1_SQL};
use super::{Database, SCHEMA_VERSION};
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};

/// Accepted differences between a migrated and a fresh schema, as `(source, diff line)`.
/// Every entry needs a comment explaining why; any other drift fails the test, and so does
/// an entry that is no longer observed.
const KNOWN_DRIFT: &[(&str, &str)] = &[
    // LEGACY_SCHEMA_SQL is a minimal synthetic v0 fixture, not a faithful pre-v1 schema.
    // migrate_v0_to_v1 adds exactly the columns real v0 databases lacked; website_url and
    // enabled_claude are not among them, so real v0 databases already had both (the
    // provider and MCP DAOs read them unconditionally).
    (
        "v0",
        "table `providers`, column `website_url`: missing after migration",
    ),
    (
        "v0",
        "table `mcp_servers`, column `enabled_claude`: missing after migration",
    ),
    // Same fixture gap: its provider_endpoints table declares no foreign key, and SQLite
    // cannot add one with ALTER TABLE, so no migration step could produce it.
    (
        "v0",
        "table `provider_endpoints`, foreign key (provider_id, app_type) -> \
         providers(id, app_type) ON UPDATE NO ACTION ON DELETE CASCADE MATCH NONE: \
         missing after migration",
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct ColumnShape {
    ty: String,
    not_null: bool,
    default: Option<String>,
    pk: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexShape {
    unique: bool,
    origin: String,
    partial: bool,
    /// `PRAGMA index_xinfo` rows rendered as text (key and auxiliary columns).
    columns: Vec<String>,
    /// Normalized `CREATE INDEX` text; `None` for automatic (constraint) indexes. Covers
    /// expression and partial indexes, whose `index_xinfo` rows carry no expression.
    definition: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ForeignKeyShape {
    table: String,
    /// `(from, to)` column pairs in declaration order.
    columns: Vec<(String, String)>,
    on_update: String,
    on_delete: String,
    match_clause: String,
}

impl std::fmt::Display for ForeignKeyShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (from, to): (Vec<&str>, Vec<&str>) = self
            .columns
            .iter()
            .map(|(from, to)| (from.as_str(), to.as_str()))
            .unzip();
        write!(
            f,
            "({}) -> {}({}) ON UPDATE {} ON DELETE {} MATCH {}",
            from.join(", "),
            self.table,
            to.join(", "),
            self.on_update,
            self.on_delete,
            self.match_clause
        )
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct TableShape {
    /// Keyed by name: ALTER TABLE appends columns, so the order may differ legitimately.
    columns: BTreeMap<String, ColumnShape>,
    indexes: BTreeMap<String, IndexShape>,
    foreign_keys: BTreeSet<ForeignKeyShape>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Fingerprint {
    tables: BTreeMap<String, TableShape>,
    /// Views and triggers as `(type, name)`.
    other_objects: BTreeSet<(String, String)>,
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Upper-cases a declared type and collapses its whitespace (`varchar( 10 )` style noise).
fn normalize_type(ty: &str) -> String {
    collapse_whitespace(&ty.to_ascii_uppercase())
}

/// Normalizes a `dflt_value`: whitespace, redundant outer parentheses, quotes and case.
fn normalize_default(default: Option<String>) -> Option<String> {
    let mut value = default?.trim().to_string();
    while value.starts_with('(') && value.ends_with(')') && wraps_whole(&value) {
        value = value[1..value.len() - 1].trim().to_string();
    }
    for quote in ['\'', '"'] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            value = value[1..value.len() - 1].to_string();
        }
    }
    Some(collapse_whitespace(&value.to_lowercase()))
}

/// Whether the leading `(` of `value` closes at its last character.
fn wraps_whole(value: &str) -> bool {
    let mut depth = 0i32;
    for (idx, ch) in value.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return idx == value.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// Normalizes `CREATE INDEX` text so formatting differences between the CREATE path and a
/// migration do not count as drift.
fn normalize_index_sql(sql: &str) -> String {
    let mut text = collapse_whitespace(&sql.to_lowercase()).replace("if not exists ", "");
    for punct in ["(", ")", ","] {
        text = text
            .replace(&format!(" {punct}"), punct)
            .replace(&format!("{punct} "), punct);
    }
    text
}

fn query_strings(conn: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = conn.prepare(sql).expect("prepare schema query");
    stmt.query_map([], |row| row.get(0))
        .expect("run schema query")
        .collect::<Result<Vec<String>, _>>()
        .expect("read schema query")
}

fn table_shape(conn: &Connection, table: &str) -> TableShape {
    let mut shape = TableShape::default();

    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\")"))
        .expect("prepare table_info");
    let columns = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                ColumnShape {
                    ty: normalize_type(&row.get::<_, String>(2)?),
                    not_null: row.get::<_, i64>(3)? != 0,
                    default: normalize_default(row.get(4)?),
                    pk: row.get(5)?,
                },
            ))
        })
        .expect("query table_info");
    for column in columns {
        let (name, column) = column.expect("read table_info");
        shape.columns.insert(name.to_lowercase(), column);
    }

    let mut stmt = conn
        .prepare(&format!("PRAGMA index_list(\"{table}\")"))
        .expect("prepare index_list");
    let indexes = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? != 0,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)? != 0,
            ))
        })
        .expect("query index_list")
        .collect::<Result<Vec<_>, _>>()
        .expect("read index_list");
    for (name, unique, origin, partial) in indexes {
        let mut stmt = conn
            .prepare(&format!("PRAGMA index_xinfo(\"{name}\")"))
            .expect("prepare index_xinfo");
        let columns = stmt
            .query_map([], |row| {
                let cid: i64 = row.get(1)?;
                let column = match row.get::<_, Option<String>>(2)? {
                    Some(column) => column.to_lowercase(),
                    None if cid == -2 => "<expression>".to_string(),
                    None => "<rowid>".to_string(),
                };
                let desc = if row.get::<_, i64>(3)? != 0 {
                    " DESC"
                } else {
                    ""
                };
                let collation: String = row.get(4)?;
                let role = if row.get::<_, i64>(5)? != 0 {
                    "key"
                } else {
                    "aux"
                };
                Ok(format!("{column}{desc} COLLATE {collation} ({role})"))
            })
            .expect("query index_xinfo")
            .collect::<Result<Vec<_>, _>>()
            .expect("read index_xinfo");
        let definition: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [&name],
                |row| row.get(0),
            )
            .expect("read index sql");
        shape.indexes.insert(
            name,
            IndexShape {
                unique,
                origin,
                partial,
                columns,
                definition: definition.as_deref().map(normalize_index_sql),
            },
        );
    }

    let mut stmt = conn
        .prepare(&format!("PRAGMA foreign_key_list(\"{table}\")"))
        .expect("prepare foreign_key_list");
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })
        .expect("query foreign_key_list")
        .collect::<Result<Vec<_>, _>>()
        .expect("read foreign_key_list");
    let mut by_id: BTreeMap<i64, ForeignKeyShape> = BTreeMap::new();
    for (id, parent, from, to, on_update, on_delete, match_clause) in rows {
        by_id
            .entry(id)
            .or_insert_with(|| ForeignKeyShape {
                table: parent.to_lowercase(),
                columns: Vec::new(),
                on_update,
                on_delete,
                match_clause,
            })
            .columns
            .push((from.to_lowercase(), to.unwrap_or_default().to_lowercase()));
    }
    shape.foreign_keys = by_id.into_values().collect();

    shape
}

fn schema_fingerprint(conn: &Connection) -> Fingerprint {
    let tables = query_strings(
        conn,
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    );
    let mut stmt = conn
        .prepare("SELECT type, name FROM sqlite_master WHERE type IN ('view', 'trigger')")
        .expect("prepare object query");
    let other_objects = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query objects")
        .collect::<Result<BTreeSet<(String, String)>, _>>()
        .expect("read objects");

    Fingerprint {
        tables: tables
            .into_iter()
            .map(|table| {
                let shape = table_shape(conn, &table);
                (table, shape)
            })
            .collect(),
        other_objects,
    }
}

/// The schema part of `Database::init`, in the same order.
fn run_startup(conn: &Connection) {
    Database::create_tables_on_conn(conn).expect("create tables");
    Database::apply_schema_migrations_on_conn(conn).expect("apply migrations");
    Database::ensure_model_pricing_seeded_on_conn(conn).expect("seed model pricing");
}

fn open_with_foreign_keys() -> Connection {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .expect("enable foreign keys");
    conn
}

fn fresh_db() -> Connection {
    let conn = open_with_foreign_keys();
    run_startup(&conn);
    conn
}

/// A v3.8.x database (schema v1) upgraded at startup.
fn migrated_from_v1() -> Connection {
    let conn = open_with_foreign_keys();
    conn.execute_batch(V3_8_SCHEMA_V1_SQL)
        .expect("seed v3.8 schema v1");
    Database::set_user_version(&conn, 1).expect("set user_version=1");
    run_startup(&conn);
    conn
}

/// A pre-versioning database (user_version 0) upgraded at startup.
fn migrated_from_v0() -> Connection {
    let conn = open_with_foreign_keys();
    conn.execute_batch(LEGACY_SCHEMA_SQL)
        .expect("seed legacy schema v0");
    run_startup(&conn);
    conn
}

fn diff_field<T: std::fmt::Debug + PartialEq>(
    out: &mut Vec<String>,
    location: &str,
    field: &str,
    fresh: &T,
    migrated: &T,
) {
    if fresh != migrated {
        out.push(format!(
            "{location}, field `{field}`: fresh={fresh:?} migrated={migrated:?}"
        ));
    }
}

fn diff_keys<'a, K: Ord + std::fmt::Display + 'a, V>(
    out: &mut Vec<String>,
    location: &str,
    kind: &str,
    fresh: &'a BTreeMap<K, V>,
    migrated: &'a BTreeMap<K, V>,
) -> Vec<(&'a K, &'a V, &'a V)> {
    let mut both = Vec::new();
    for (key, fresh_value) in fresh {
        match migrated.get(key) {
            Some(migrated_value) => both.push((key, fresh_value, migrated_value)),
            None => out.push(format!("{location}{kind} `{key}`: missing after migration")),
        }
    }
    for key in migrated.keys().filter(|key| !fresh.contains_key(*key)) {
        out.push(format!("{location}{kind} `{key}`: only after migration"));
    }
    both
}

/// Readable differences, one line per (table, column/index/foreign key, field).
fn schema_diff(fresh: &Fingerprint, migrated: &Fingerprint) -> Vec<String> {
    let mut out = Vec::new();
    for (table, fresh_table, migrated_table) in
        diff_keys(&mut out, "", "table", &fresh.tables, &migrated.tables)
    {
        let location = format!("table `{table}`, ");
        for (column, f, m) in diff_keys(
            &mut out,
            &location,
            "column",
            &fresh_table.columns,
            &migrated_table.columns,
        ) {
            let location = format!("table `{table}`, column `{column}`");
            diff_field(&mut out, &location, "type", &f.ty, &m.ty);
            diff_field(&mut out, &location, "not_null", &f.not_null, &m.not_null);
            diff_field(&mut out, &location, "default", &f.default, &m.default);
            diff_field(&mut out, &location, "pk", &f.pk, &m.pk);
        }
        for (index, f, m) in diff_keys(
            &mut out,
            &location,
            "index",
            &fresh_table.indexes,
            &migrated_table.indexes,
        ) {
            let location = format!("table `{table}`, index `{index}`");
            diff_field(&mut out, &location, "unique", &f.unique, &m.unique);
            diff_field(&mut out, &location, "origin", &f.origin, &m.origin);
            diff_field(&mut out, &location, "partial", &f.partial, &m.partial);
            diff_field(&mut out, &location, "columns", &f.columns, &m.columns);
            diff_field(
                &mut out,
                &location,
                "definition",
                &f.definition,
                &m.definition,
            );
        }
        for fk in fresh_table
            .foreign_keys
            .difference(&migrated_table.foreign_keys)
        {
            out.push(format!(
                "table `{table}`, foreign key {fk}: missing after migration"
            ));
        }
        for fk in migrated_table
            .foreign_keys
            .difference(&fresh_table.foreign_keys)
        {
            out.push(format!(
                "table `{table}`, foreign key {fk}: only after migration"
            ));
        }
    }
    for object in fresh.other_objects.difference(&migrated.other_objects) {
        out.push(format!("{object:?}: missing after migration"));
    }
    for object in migrated.other_objects.difference(&fresh.other_objects) {
        out.push(format!("{object:?}: only after migration"));
    }
    out
}

fn assert_equivalent_to_fresh(source: &str, migrated: &Connection) {
    assert_eq!(
        Database::get_user_version(migrated).expect("read user_version"),
        SCHEMA_VERSION,
        "{source}: user_version after migration"
    );
    let fresh = fresh_db();
    let diff = schema_diff(&schema_fingerprint(&fresh), &schema_fingerprint(migrated));
    let known: Vec<&str> = KNOWN_DRIFT
        .iter()
        .filter(|(known_source, _)| *known_source == source)
        .map(|(_, line)| *line)
        .collect();

    let drift: Vec<&str> = diff
        .iter()
        .map(String::as_str)
        .filter(|line| !known.contains(line))
        .collect();
    assert!(
        drift.is_empty(),
        "schema drift between a fresh database and one migrated from {source}:\n{}",
        drift.join("\n")
    );
    let stale: Vec<&str> = known
        .into_iter()
        .filter(|line| !diff.iter().any(|observed| observed == line))
        .collect();
    assert!(
        stale.is_empty(),
        "KNOWN_DRIFT entries for {source} are no longer observed, remove them:\n{}",
        stale.join("\n")
    );
}

#[test]
fn fresh_schema_reaches_current_version() {
    let conn = fresh_db();
    assert_eq!(
        Database::get_user_version(&conn).expect("read user_version"),
        SCHEMA_VERSION
    );
    let fingerprint = schema_fingerprint(&conn);
    assert!(fingerprint.tables.contains_key("providers"));
    assert!(fingerprint.tables.contains_key("proxy_request_logs"));
}

#[test]
fn schema_migrated_from_v1_matches_fresh_schema() {
    assert_equivalent_to_fresh("v1", &migrated_from_v1());
}

#[test]
fn schema_migrated_from_v0_matches_fresh_schema() {
    assert_equivalent_to_fresh("v0", &migrated_from_v0());
}

#[test]
fn startup_sequence_is_idempotent() {
    for (source, conn) in [
        ("fresh", fresh_db()),
        ("v1", migrated_from_v1()),
        ("v0", migrated_from_v0()),
    ] {
        let first = schema_fingerprint(&conn);
        run_startup(&conn);
        let second = schema_fingerprint(&conn);
        let diff = schema_diff(&first, &second);
        assert!(
            diff.is_empty(),
            "{source}: a second startup changed the schema:\n{}",
            diff.join("\n")
        );
        assert_eq!(
            Database::get_user_version(&conn).expect("read user_version"),
            SCHEMA_VERSION,
            "{source}"
        );
    }
}

/// The comparison itself: a column that exists on one side only, a changed constraint and a
/// changed index all show up as readable (table, column/index, field) lines.
#[test]
fn schema_diff_reports_table_column_and_field() {
    let fresh = Connection::open_in_memory().expect("open memory db");
    fresh
        .execute_batch(
            "CREATE TABLE items (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT 'x',
                added INTEGER
            );
            CREATE INDEX idx_items_name ON items(name);",
        )
        .expect("create fresh schema");
    let migrated = Connection::open_in_memory().expect("open memory db");
    migrated
        .execute_batch(
            "CREATE TABLE items (
                id TEXT PRIMARY KEY,
                name TEXT DEFAULT \"X\"
            );
            CREATE INDEX idx_items_name ON items(name DESC);",
        )
        .expect("create migrated schema");

    let diff = schema_diff(&schema_fingerprint(&fresh), &schema_fingerprint(&migrated));
    assert_eq!(
        diff,
        vec![
            "table `items`, column `added`: missing after migration".to_string(),
            "table `items`, column `name`, field `not_null`: fresh=true migrated=false".to_string(),
            "table `items`, index `idx_items_name`, field `columns`: \
             fresh=[\"name COLLATE BINARY (key)\", \"<rowid> COLLATE BINARY (aux)\"] \
             migrated=[\"name DESC COLLATE BINARY (key)\", \"<rowid> COLLATE BINARY (aux)\"]"
                .to_string(),
            "table `items`, index `idx_items_name`, field `definition`: \
             fresh=Some(\"create index idx_items_name on items(name)\") \
             migrated=Some(\"create index idx_items_name on items(name desc)\")"
                .to_string(),
        ]
    );
}

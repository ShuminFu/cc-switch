//! Canonical table and index DDL for imported databases (CCS-033 / P4-07).
//!
//! An SQL import, a sync download and a `.db` restore all build a staging
//! database from foreign input and then copy it whole into the live database.
//! The import authorizer keeps the input inside the staging file, but the
//! input still decides the *definitions* of the app's tables: a dump can
//! declare `settings` with a restrictive `CHECK` constraint or add an extra
//! `UNIQUE` index, and `CREATE TABLE IF NOT EXISTS` never replaces it. Such a
//! table would then refuse later writes of the app (a denial of service that
//! survives restarts) or change their meaning.
//!
//! [`canonicalize_app_tables`] rebuilds every app table whose definition
//! differs from the one this build creates, copying the rows of the columns
//! both sides have, and replaces the indexes on app tables with the app's
//! own. Tables the app does not know are left alone.

use rusqlite::Connection;

use super::Database;
use crate::error::AppError;

fn db_err(context: &'static str) -> impl Fn(rusqlite::Error) -> AppError {
    move |e| AppError::Database(format!("{context}: {e}"))
}

fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

/// `(name, table, sql)` of one schema object.
type SchemaObject = (String, String, String);

/// `(name, table, sql)` of the tables or indexes with stored DDL.
fn objects(conn: &Connection, kind: &str) -> Result<Vec<SchemaObject>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT name, tbl_name, sql FROM sqlite_master
             WHERE type = ?1 AND sql IS NOT NULL AND name NOT LIKE 'sqlite_%'
             ORDER BY rowid",
        )
        .map_err(db_err("读取表结构失败"))?;
    let rows = stmt
        .query_map([kind], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(db_err("读取表结构失败"))?;
    rows.collect::<Result<_, _>>()
        .map_err(db_err("读取表结构失败"))
}

fn columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({})", quote(table)))
        .map_err(db_err("读取列信息失败"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_err("读取列信息失败"))?;
    rows.collect::<Result<_, _>>()
        .map_err(db_err("读取列信息失败"))
}

/// Table and index DDL of a fresh database of this build.
fn canonical_ddl() -> Result<(Vec<SchemaObject>, Vec<SchemaObject>), AppError> {
    let canonical = Database::memory()?;
    let conn = crate::database::lock_conn!(canonical.conn);
    let tables = objects(&conn, "table")?
        .into_iter()
        .filter(|(_, _, sql)| {
            sql.trim_start()
                .to_ascii_uppercase()
                .starts_with("CREATE TABLE")
        })
        .collect();
    Ok((tables, objects(&conn, "index")?))
}

/// Rebuild the app tables of `conn` whose DDL differs from this build's and
/// replace the indexes on app tables with the canonical set. Runs after the
/// schema migrations, so the staging tables already have every column.
pub(crate) fn canonicalize_app_tables(conn: &Connection) -> Result<(), AppError> {
    let (tables, indexes) = canonical_ddl()?;
    let staged_tables = objects(conn, "table")?;
    let staged_indexes = objects(conn, "index")?;
    let is_app_table = |name: &str| tables.iter().any(|(t, _, _)| t.eq_ignore_ascii_case(name));

    // Foreign keys must be off while tables are renamed and dropped: with
    // them on, a rename rewrites the REFERENCES clauses of child tables and
    // dropping the renamed parent fires ON DELETE CASCADE, wiping every child
    // row. A genuine dump ends with `PRAGMA foreign_keys=ON;`, so they can be
    // on here. The pragma is a no-op inside a transaction, so it is switched
    // before the savepoint and restored after it; foreign keys are checked
    // later (DB-01).
    let foreign_keys: bool = conn
        .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
        .map_err(db_err("读取外键设置失败"))?;
    conn.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(db_err("关闭外键约束失败"))?;
    // Renames must not rewrite references in other objects (they are replaced
    // or dropped anyway).
    if let Err(e) =
        conn.execute_batch("PRAGMA legacy_alter_table = ON; SAVEPOINT canonical_schema;")
    {
        if foreign_keys {
            let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        }
        return Err(db_err("开始规范化表结构失败")(e));
    }
    let result = (|| -> Result<(), AppError> {
        for (name, _, sql) in &tables {
            let staged = staged_tables
                .iter()
                .find(|(t, _, _)| t.eq_ignore_ascii_case(name));
            match staged {
                Some((_, _, staged_sql)) if staged_sql == sql => {}
                Some((staged_name, _, _)) => rebuild_table(conn, staged_name, name, sql)?,
                None => conn.execute_batch(sql).map_err(db_err("创建表失败"))?,
            }
        }
        // Indexes on app tables: drop the ones the app does not define the
        // same way (a rebuilt table has lost its indexes already), then
        // create the canonical ones that are missing.
        for (name, table, sql) in &staged_indexes {
            if !is_app_table(table) {
                continue;
            }
            if !indexes.iter().any(|(n, _, s)| n == name && s == sql) {
                conn.execute(&format!("DROP INDEX IF EXISTS {}", quote(name)), [])
                    .map_err(db_err("删除索引失败"))?;
            }
        }
        let present: Vec<String> = objects(conn, "index")?
            .into_iter()
            .map(|(n, _, _)| n)
            .collect();
        for (name, _, sql) in &indexes {
            if !present.contains(name) {
                conn.execute_batch(sql).map_err(db_err("创建索引失败"))?;
            }
        }
        Ok(())
    })();
    let end = match &result {
        Ok(()) => "RELEASE canonical_schema;",
        Err(_) => "ROLLBACK TO canonical_schema; RELEASE canonical_schema;",
    };
    let mut finish = conn.execute_batch(&format!("{end} PRAGMA legacy_alter_table = OFF;"));
    if foreign_keys {
        let restore = conn.execute_batch("PRAGMA foreign_keys = ON;");
        finish = finish.and(restore);
    }
    result?;
    finish.map_err(db_err("完成规范化表结构失败"))
}

fn rebuild_table(
    conn: &Connection,
    staged_name: &str,
    name: &str,
    canonical_sql: &str,
) -> Result<(), AppError> {
    log::info!("[Import] Rebuilding table {name} with the canonical definition");
    let old = format!("__ccs_import_{name}");
    let sequence: Option<i64> = conn
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = ?1",
            [staged_name],
            |row| row.get(0),
        )
        .ok();
    conn.execute(
        &format!(
            "ALTER TABLE {} RENAME TO {}",
            quote(staged_name),
            quote(&old)
        ),
        [],
    )
    .map_err(db_err("重命名表失败"))?;
    conn.execute_batch(canonical_sql)
        .map_err(db_err("创建规范表失败"))?;
    let new_columns = columns(conn, name)?;
    let shared: Vec<String> = columns(conn, &old)?
        .into_iter()
        .filter(|c| new_columns.iter().any(|n| n.eq_ignore_ascii_case(c)))
        .map(|c| quote(&c))
        .collect();
    if !shared.is_empty() {
        let list = shared.join(", ");
        conn.execute(
            &format!(
                "INSERT INTO {} ({list}) SELECT {list} FROM {}",
                quote(name),
                quote(&old)
            ),
            [],
        )
        .map_err(db_err("复制表数据失败"))?;
    }
    conn.execute(&format!("DROP TABLE {}", quote(&old)), [])
        .map_err(db_err("删除旧表失败"))?;
    if let Some(seq) = sequence {
        let updated = conn
            .execute(
                "UPDATE sqlite_sequence SET seq = MAX(seq, ?2) WHERE name = ?1",
                rusqlite::params![name, seq],
            )
            .map_err(db_err("恢复自增序列失败"))?;
        if updated == 0 {
            conn.execute(
                "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)",
                rusqlite::params![name, seq],
            )
            .map_err(db_err("恢复自增序列失败"))?;
        }
    }
    Ok(())
}

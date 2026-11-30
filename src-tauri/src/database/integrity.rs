//! Database integrity check and recovery (SR-05).
//!
//! `PRAGMA quick_check` runs in the background after startup. When it finds
//! problems the UI offers three ways out:
//!
//! * restore the newest backup that passes the check,
//! * export whatever rows are still readable as an importable SQL file,
//! * start fresh (the damaged file is kept next to the backups).
//!
//! When the database cannot even be opened at startup, the same recovery is
//! offered by the native init-error dialog through the file-level helpers
//! ([`restore_latest_backup_file`], [`start_fresh_file`]).

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Local, Utc};
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use super::{lock_conn, Database};
use crate::config::get_app_config_dir;
use crate::error::AppError;

/// Result of an integrity check, shown by the recovery dialog.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityReport {
    pub ok: bool,
    /// Messages from `PRAGMA quick_check` (at most [`MAX_PROBLEMS`]).
    pub problems: Vec<String>,
    /// File name of the newest backup that passes the check, if any.
    pub latest_backup: Option<String>,
}

/// Result of [`export_readable`].
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReadableExport {
    pub path: String,
    pub tables: u32,
    pub rows: u32,
    /// Tables (or parts of them) that could not be read.
    pub skipped: Vec<String>,
}

const MAX_PROBLEMS: usize = 20;

/// Problems reported by `PRAGMA quick_check` (empty = healthy). A check that
/// cannot run at all counts as a problem.
pub fn quick_check_conn(conn: &Connection) -> Vec<String> {
    let run = || -> rusqlite::Result<Vec<String>> {
        let mut stmt = conn.prepare(&format!("PRAGMA quick_check({MAX_PROBLEMS})"))?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect()
    };
    match run() {
        Ok(rows) if rows.len() == 1 && rows[0] == "ok" => Vec::new(),
        Ok(rows) => rows,
        Err(e) => vec![e.to_string()],
    }
}

/// [`quick_check_conn`] on a file, opened read-only.
pub fn quick_check_file(path: &Path) -> Vec<String> {
    match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        // FTS5 tables (UX-11) cannot validate their inverted index on a
        // read-only handle; the b-tree pages are still checked, so that one
        // message is not a sign of damage.
        Ok(conn) => quick_check_conn(&conn)
            .into_iter()
            .filter(|m| !is_readonly_fts_notice(m))
            .collect(),
        Err(e) => vec![e.to_string()],
    }
}

fn is_readonly_fts_notice(message: &str) -> bool {
    message.contains("unable to validate the inverted index")
        && message.contains("readonly database")
}

/// Whether an open/init error message means the file is damaged.
pub fn is_corruption_error(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("malformed") || m.contains("not a database") || m.contains("corrupt")
}

/// The newest `*.db` backup in `dir` that passes the integrity check.
pub fn latest_healthy_backup(dir: &Path) -> Option<PathBuf> {
    let mut backups: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "db"))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    backups.sort_by_key(|b| std::cmp::Reverse(b.0));
    backups
        .into_iter()
        .map(|(_, p)| p)
        .find(|p| quick_check_file(p).is_empty())
}

fn backups_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

fn timestamp() -> String {
    Local::now().format("%Y%m%d_%H%M%S").to_string()
}

fn sql_literal(value: rusqlite::types::ValueRef<'_>) -> String {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => "NULL".into(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(f) => f.to_string(),
        ValueRef::Text(t) => format!("'{}'", String::from_utf8_lossy(t).replace('\'', "''")),
        ValueRef::Blob(bytes) => {
            let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
            format!("X'{hex}'")
        }
    }
}

/// Dump every row that can still be read, table by table, as SQL in the
/// format of the regular export (importable with "Import"). Read errors stop
/// the affected table and are listed in `skipped`.
pub fn dump_readable(conn: &Connection) -> (String, u32, u32, Vec<String>) {
    let mut out = String::new();
    let mut skipped = Vec::new();
    let (mut table_count, mut row_count) = (0u32, 0u32);
    let user_version: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    out.push_str(&format!(
        "-- CC Switch SQLite 导出\n-- recovered from a damaged database: {}\n-- user_version: {user_version}\n",
        Utc::now().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str("PRAGMA foreign_keys=OFF;\n");
    out.push_str(&format!("PRAGMA user_version={user_version};\n"));
    out.push_str("BEGIN TRANSACTION;\n");

    let schema: Vec<(String, String, String)> = match conn
        .prepare(
            "SELECT type, name, sql FROM sqlite_master
             WHERE sql NOT NULL AND type IN ('table','index') AND name NOT LIKE 'sqlite_%'
             ORDER BY type='table' DESC, name",
        )
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        }) {
        Ok(s) => s,
        Err(e) => {
            skipped.push(format!("schema: {e}"));
            Vec::new()
        }
    };
    for (_, _, sql) in &schema {
        out.push_str(sql);
        out.push_str(";\n");
    }
    for (kind, table, _) in &schema {
        if kind != "table" {
            continue;
        }
        let mut stmt = match conn.prepare(&format!("SELECT * FROM \"{table}\"")) {
            Ok(s) => s,
            Err(e) => {
                skipped.push(format!("{table}: {e}"));
                continue;
            }
        };
        let columns: Vec<String> = stmt
            .column_names()
            .iter()
            .map(|c| format!("\"{c}\""))
            .collect();
        let cols = columns.join(", ");
        let mut rows = match stmt.query([]) {
            Ok(r) => r,
            Err(e) => {
                skipped.push(format!("{table}: {e}"));
                continue;
            }
        };
        table_count += 1;
        loop {
            match rows.next() {
                Ok(Some(row)) => {
                    let values: Vec<String> = (0..columns.len())
                        .map(|i| row.get_ref(i).map(sql_literal).unwrap_or("NULL".into()))
                        .collect();
                    out.push_str(&format!(
                        "INSERT OR IGNORE INTO \"{table}\" ({cols}) VALUES ({});\n",
                        values.join(", ")
                    ));
                    row_count += 1;
                }
                Ok(None) => break,
                Err(e) => {
                    skipped.push(format!("{table} (partially): {e}"));
                    break;
                }
            }
        }
    }
    out.push_str("COMMIT;\nPRAGMA foreign_keys=ON;\n");
    (out, table_count, row_count, skipped)
}

fn write_readable(conn: &Connection, out_path: &Path) -> Result<ReadableExport, AppError> {
    let (sql, tables, rows, skipped) = dump_readable(conn);
    crate::config::atomic_write(out_path, sql.as_bytes())?;
    Ok(ReadableExport {
        path: out_path.display().to_string(),
        tables,
        rows,
        skipped,
    })
}

/// Export the readable rows of the database file at `db_path`.
pub fn export_readable_file(db_path: &Path, out_path: &Path) -> Result<ReadableExport, AppError> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| AppError::Database(e.to_string()))?;
    write_readable(&conn, out_path)
}

/// Move the damaged database (and its WAL/SHM files) out of the way. Returns
/// the new path of the main file.
pub fn move_aside(db_path: &Path) -> Result<PathBuf, AppError> {
    let dir = backups_dir(db_path);
    fs::create_dir_all(&dir).map_err(|e| AppError::io(&dir, e))?;
    let target = dir.join(format!("corrupt_{}.db.bak", timestamp()));
    fs::rename(db_path, &target).map_err(|e| AppError::io(db_path, e))?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", db_path.display()));
        if side.exists() {
            let side_target = PathBuf::from(format!("{}{suffix}", target.display()));
            if let Err(e) = fs::rename(&side, &side_target) {
                log::warn!("[db-recovery] could not move {}: {e}", side.display());
            }
        }
    }
    Ok(target)
}

/// Startup recovery (database could not be opened): keep the damaged file,
/// export its readable rows next to it, and put the newest healthy backup in
/// place. Returns the backup used.
pub fn restore_latest_backup_file(db_path: &Path) -> Result<PathBuf, AppError> {
    let backup = latest_healthy_backup(&backups_dir(db_path))
        .ok_or_else(|| AppError::Message("no healthy backup found".into()))?;
    start_fresh_file(db_path)?;
    fs::copy(&backup, db_path).map_err(|e| AppError::io(db_path, e))?;
    Ok(backup)
}

/// Startup recovery: move the damaged file aside (with a readable-rows SQL
/// export next to it) so a new database is created. Returns the kept copy.
pub fn start_fresh_file(db_path: &Path) -> Result<PathBuf, AppError> {
    let kept = move_aside(db_path)?;
    let sql_path = kept.with_extension("readable.sql");
    match export_readable_file(&kept, &sql_path) {
        Ok(r) => log::info!(
            "[db-recovery] exported {} readable row(s) to {}",
            r.rows,
            r.path
        ),
        Err(e) => log::warn!("[db-recovery] readable export failed: {e}"),
    }
    Ok(kept)
}

impl Database {
    /// `PRAGMA quick_check` on the open database (empty = healthy).
    pub fn quick_check(&self) -> Result<Vec<String>, AppError> {
        let conn = lock_conn!(self.conn);
        Ok(quick_check_conn(&conn))
    }

    /// Run the check and describe the recovery options.
    pub fn integrity_report(&self) -> Result<IntegrityReport, AppError> {
        let problems = self.quick_check()?;
        let latest_backup = if problems.is_empty() {
            None
        } else {
            latest_healthy_backup(&get_app_config_dir().join("backups"))
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        };
        Ok(IntegrityReport {
            ok: problems.is_empty(),
            problems,
            latest_backup,
        })
    }

    /// Export the readable rows of the open database.
    pub fn export_readable(&self, out_path: &Path) -> Result<ReadableExport, AppError> {
        let conn = lock_conn!(self.conn);
        write_readable(&conn, out_path)
    }

    /// Keep a copy of the damaged file (best effort) before overwriting it.
    fn keep_damaged_copy(db_path: &Path) -> Option<PathBuf> {
        if !db_path.exists() {
            return None;
        }
        let dir = backups_dir(db_path);
        fs::create_dir_all(&dir).ok()?;
        let target = dir.join(format!("corrupt_{}.db.bak", timestamp()));
        match fs::copy(db_path, &target) {
            Ok(_) => {
                let wal = PathBuf::from(format!("{}-wal", db_path.display()));
                if wal.exists() {
                    let _ = fs::copy(&wal, PathBuf::from(format!("{}-wal", target.display())));
                }
                Some(target)
            }
            Err(e) => {
                log::warn!("[db-recovery] could not keep a copy of the damaged database: {e}");
                None
            }
        }
    }

    /// Replace the open database's content with `source` (a database file or
    /// a fresh in-memory database), then bring the schema up to date.
    fn replace_content_from(&self, source: &Connection) -> Result<(), AppError> {
        {
            let mut conn = lock_conn!(self.conn);
            let backup =
                Backup::new(source, &mut conn).map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        self.create_tables()?;
        self.apply_schema_migrations()?;
        self.ensure_model_pricing_seeded()?;
        let problems = self.quick_check()?;
        if !problems.is_empty() {
            return Err(AppError::Database(format!(
                "database still damaged after recovery: {}",
                problems.join("; ")
            )));
        }
        Ok(())
    }

    /// Recovery: restore the newest healthy backup into the open database.
    /// The damaged file is copied to `backups/corrupt_<ts>.db.bak` first.
    /// Returns the backup file name.
    pub fn recover_from_latest_backup(&self, db_path: &Path) -> Result<String, AppError> {
        let backup = latest_healthy_backup(&backups_dir(db_path))
            .ok_or_else(|| AppError::Message("no healthy backup found".into()))?;
        Self::keep_damaged_copy(db_path);
        let source = Connection::open_with_flags(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| AppError::Database(e.to_string()))?;
        self.replace_content_from(&source)?;
        let name = backup
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        log::info!("[db-recovery] restored {name}");
        Ok(name)
    }

    /// Recovery: replace the open database by an empty one. The damaged file
    /// is copied to `backups/corrupt_<ts>.db.bak` first; returns that path.
    pub fn recover_start_fresh(&self, db_path: &Path) -> Result<Option<String>, AppError> {
        let kept = Self::keep_damaged_copy(db_path);
        let fresh = Database::memory()?;
        {
            let fresh_conn = lock_conn!(fresh.conn);
            fresh_conn
                .pragma_update(None, "user_version", super::SCHEMA_VERSION)
                .map_err(|e| AppError::Database(e.to_string()))?;
            self.replace_content_from(&fresh_conn)?;
        }
        Ok(kept.map(|p| p.display().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::ReadCache;
    use std::io::{Seek, SeekFrom, Write};
    use std::sync::Mutex;

    const PAGE: u64 = 4096;

    /// A database file with enough rows to span many pages.
    fn healthy_db(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "PRAGMA page_size=4096;
             CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT);
             CREATE TABLE keep (k TEXT PRIMARY KEY, v TEXT);
             INSERT INTO keep VALUES ('a', 'survives');",
        )
        .unwrap();
        let body = "x".repeat(500);
        for i in 0..400 {
            conn.execute(
                "INSERT INTO notes (id, body) VALUES (?1, ?2)",
                rusqlite::params![i, body],
            )
            .unwrap();
        }
    }

    /// Overwrite some pages in the middle of the file with garbage.
    fn corrupt(path: &Path) {
        let len = fs::metadata(path).unwrap().len();
        assert!(len > PAGE * 10, "fixture spans several pages");
        let mut f = fs::OpenOptions::new().write(true).open(path).unwrap();
        for page in [len / PAGE / 2, len / PAGE / 2 + 1, len / PAGE - 2] {
            f.seek(SeekFrom::Start(page * PAGE)).unwrap();
            f.write_all(&[0xA5; PAGE as usize]).unwrap();
        }
        f.sync_all().unwrap();
    }

    fn open_as_database(path: &Path) -> Database {
        let conn = Connection::open(path).unwrap();
        Database {
            conn: Mutex::new(conn),
            read_cache: ReadCache::default(),
        }
    }

    #[test]
    fn corrupted_file_fails_quick_check() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("cc-switch.db");
        healthy_db(&db);
        assert!(quick_check_file(&db).is_empty());
        corrupt(&db);
        let problems = quick_check_file(&db);
        assert!(!problems.is_empty());
        assert!(problems.len() <= MAX_PROBLEMS);

        let opened = open_as_database(&db);
        let report = opened.integrity_report().unwrap();
        assert!(!report.ok);
    }

    #[test]
    fn readable_rows_are_exported_from_a_corrupted_file() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("cc-switch.db");
        healthy_db(&db);
        corrupt(&db);
        let out = dir.path().join("recovered.sql");
        let r = export_readable_file(&db, &out).unwrap();
        assert_eq!(r.tables, 2);
        assert!(r.rows >= 1, "{r:?}");
        let sql = fs::read_to_string(&out).unwrap();
        assert!(sql.contains("survives"));
        // The export loads into a new database.
        let target = Connection::open_in_memory().unwrap();
        target.execute_batch(&sql).unwrap();
        let v: String = target
            .query_row("SELECT v FROM keep WHERE k = 'a'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "survives");
    }

    #[test]
    fn startup_recovery_restores_latest_healthy_backup() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("cc-switch.db");
        let backups = dir.path().join("backups");
        fs::create_dir_all(&backups).unwrap();
        healthy_db(&db);
        // An older healthy backup and a newer damaged one.
        fs::copy(&db, backups.join("db_backup_1.db")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::copy(&db, backups.join("db_backup_2.db")).unwrap();
        corrupt(&backups.join("db_backup_2.db"));
        corrupt(&db);

        let used = restore_latest_backup_file(&db).unwrap();
        assert!(used.ends_with("db_backup_1.db"));
        assert!(quick_check_file(&db).is_empty());
        let names: Vec<String> = fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(names
            .iter()
            .any(|n| n.starts_with("corrupt_") && n.ends_with(".db.bak")));
        assert!(names.iter().any(|n| n.ends_with(".readable.sql")));
    }

    #[test]
    fn startup_start_fresh_moves_the_damaged_file_aside() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("cc-switch.db");
        healthy_db(&db);
        corrupt(&db);
        let kept = start_fresh_file(&db).unwrap();
        assert!(kept.exists());
        assert!(!db.exists(), "a new database is created on the next open");
    }

    #[test]
    fn in_app_recovery_from_backup_and_start_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("cc-switch.db");
        let backups = dir.path().join("backups");
        fs::create_dir_all(&backups).unwrap();

        // A real CC Switch database with one provider, backed up, then damaged.
        {
            let db = open_as_database(&db_path);
            db.create_tables().unwrap();
            db.apply_schema_migrations().unwrap();
            let p = crate::provider::Provider::with_id(
                "p1".into(),
                "Kept".into(),
                serde_json::json!({"env": {}}),
                None,
            );
            db.save_provider("claude", &p).unwrap();
            let conn = db.conn.lock().unwrap();
            let body = "y".repeat(800);
            for i in 0..300 {
                conn.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2)",
                    rusqlite::params![format!("filler_{i}"), body],
                )
                .unwrap();
            }
        }
        fs::copy(&db_path, backups.join("db_backup_1.db")).unwrap();
        corrupt(&db_path);

        let db = open_as_database(&db_path);
        assert!(!db.quick_check().unwrap().is_empty());
        let used = db.recover_from_latest_backup(&db_path).unwrap();
        assert_eq!(used, "db_backup_1.db");
        assert!(db.quick_check().unwrap().is_empty());
        assert!(db.get_provider_by_id("p1", "claude").unwrap().is_some());

        corrupt(&db_path);
        let db = open_as_database(&db_path);
        let kept = db.recover_start_fresh(&db_path).unwrap();
        assert!(kept.is_some_and(|k| Path::new(&k).exists()));
        assert!(db.quick_check().unwrap().is_empty());
        assert!(db.get_provider_by_id("p1", "claude").unwrap().is_none());
        assert!(db.get_all_providers("claude").unwrap().is_empty());
    }
}

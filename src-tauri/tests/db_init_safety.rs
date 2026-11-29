//! Database initialization safety (FIX-02 / QA-05).
#![allow(clippy::disallowed_methods)]

use rusqlite::Connection;

#[path = "support.rs"]
mod support;
use support::{ensure_test_home, reset_test_fs, test_mutex};

use cc_switch_lib::Database;

fn db_path() -> std::path::PathBuf {
    ensure_test_home().join(".cc-switch").join("cc-switch.db")
}

fn user_version(path: &std::path::Path) -> i32 {
    let conn = Connection::open(path).expect("open db");
    conn.query_row("PRAGMA user_version;", [], |r| r.get(0))
        .expect("read user_version")
}

#[test]
fn newer_database_is_left_untouched() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    let path = db_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE future_table (id INTEGER PRIMARY KEY, payload TEXT);
             INSERT INTO future_table (payload) VALUES ('keep');
             PRAGMA user_version = 9999;",
        )
        .unwrap();
    }
    let before = std::fs::read(&path).unwrap();

    assert!(Database::init().is_err(), "newer DB must be rejected");

    let after = std::fs::read(&path).unwrap();
    assert_eq!(
        before, after,
        "newer DB must not be modified before rejection"
    );
}

#[test]
fn upgrade_takes_backup_before_schema_changes() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    let path = db_path();

    // Fresh install at the current schema version.
    drop(Database::init().expect("fresh init"));
    let current = user_version(&path);
    assert!(current > 1);

    // Pretend the DB comes from the previous release.
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!("PRAGMA user_version = {};", current - 1))
            .unwrap();
    }

    drop(Database::init().expect("upgrade init"));
    assert_eq!(user_version(&path), current);

    let backups: Vec<_> = std::fs::read_dir(path.parent().unwrap().join("backups"))
        .expect("backups dir")
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("db_backup_"))
        .collect();
    assert_eq!(backups.len(), 1, "exactly one pre-migration backup");
    assert_eq!(
        user_version(&backups[0].path()),
        current - 1,
        "backup must capture the pre-migration schema version"
    );
}

#[test]
fn fresh_database_passes_integrity_checks() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    drop(Database::init().expect("fresh init"));
    let conn = Connection::open(db_path()).unwrap();
    let integrity: String = conn
        .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let fk_violations: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(fk_violations, 0);
}

#[test]
fn database_uses_wal_journal_mode() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    let db = Database::init().expect("init");
    let conn = Connection::open(db_path()).unwrap();
    let mode: String = conn
        .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode.to_lowercase(), "wal");
    drop(db);
}

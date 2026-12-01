
use super::*;
use crate::database::Database;

fn exported_header() -> &'static str {
    CC_SWITCH_SQL_EXPORT_HEADER
}

fn fresh_db() -> Database {
    let db = Database::memory().expect("memory db");
    let provider = crate::provider::Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        serde_json::json!({"env": {"ANTHROPIC_API_KEY": "k"}}),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("seed provider");
    db
}

fn base_dump(db: &Database) -> String {
    db.export_sql_string().expect("export")
}

#[test]
fn legitimate_export_round_trips() {
    let db = fresh_db();
    let dump = base_dump(&db);
    let target = fresh_db();
    target.import_sql_string(&dump).expect("import own export");
}

/// SEC-02 AC: real exports written by earlier releases still import
/// through the authorizer (fixtures produced by building and running
/// those versions' own exporter).
#[test]
#[serial_test::serial]
fn exports_from_earlier_releases_still_import() {
    for (version, dump) in [
        (
            "3.13.0",
            include_str!("../../../tests/fixtures/sync/export-3.13.0.sql"),
        ),
        (
            "3.15.0",
            include_str!("../../../tests/fixtures/sync/export-3.15.0.sql"),
        ),
        (
            "3.16.5",
            include_str!("../../../tests/fixtures/sync/export-3.16.5.sql"),
        ),
        (
            "3.17.0",
            include_str!("../../../tests/fixtures/sync/export-3.17.0.sql"),
        ),
        (
            "3.16.5-v14",
            include_str!("../../../tests/fixtures/sync/export-3.16.5-v14.sql"),
        ),
    ] {
        let target = fresh_db();
        target
            .import_sql_string(dump)
            .unwrap_or_else(|e| panic!("{version} export rejected: {e}"));
        // The sync path (WebDAV/S3) goes through the same authorizer.
        fresh_db()
            .import_sql_string_for_sync(dump)
            .unwrap_or_else(|e| panic!("{version} sync import rejected: {e}"));
        let provider = target
            .get_provider_by_id("legacy", "claude")
            .unwrap()
            .unwrap_or_else(|| panic!("{version}: provider missing after import"));
        assert_eq!(
            provider.settings_config["env"]["ANTHROPIC_BASE_URL"], "https://api.example.com",
            "{version}"
        );
    }
}

#[test]
fn rejects_attach_database() {
    let dir = tempfile::tempdir().unwrap();
    let evil = dir.path().join("evil.db");
    let db = fresh_db();
    let dump = base_dump(&db).replace(
        "COMMIT;",
        &format!("ATTACH DATABASE '{}' AS x;\nCOMMIT;", evil.display()),
    );
    assert!(
        dump.starts_with(exported_header()) || dump.trim_start().starts_with(exported_header())
    );
    let target = fresh_db();
    assert!(target.import_sql_string(&dump).is_err());
    assert!(!evil.exists());
}

#[test]
fn rejects_trigger_and_view() {
    let db = fresh_db();
    for extra in [
        "CREATE TRIGGER t AFTER INSERT ON providers BEGIN UPDATE providers SET name='x'; END;",
        "CREATE VIEW v AS SELECT 1;",
        "CREATE TEMP TABLE t(x);",
        "PRAGMA writable_schema=ON;",
        "SELECT load_extension('x');",
    ] {
        let dump = base_dump(&db).replace("COMMIT;", &format!("{extra}\nCOMMIT;"));
        let target = fresh_db();
        assert!(
            target.import_sql_string(&dump).is_err(),
            "should reject: {extra}"
        );
    }
}

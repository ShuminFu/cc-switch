
use super::*;
use serial_test::serial;

struct Env {
    _dir: tempfile::TempDir,
    db: Database,
    db_path: PathBuf,
    backups: PathBuf,
    saved: Option<std::ffi::OsString>,
}

impl Env {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let saved = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        let db_path = get_app_config_dir().join("cc-switch.db");
        let db = Database::init_at(&db_path).expect("live db");
        let p = crate::provider::Provider::with_id(
            "live".into(),
            "Live".into(),
            serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://live.example"}}),
            None,
        );
        db.save_provider("claude", &p).expect("seed");
        let backups = get_app_config_dir().join("backups");
        fs::create_dir_all(&backups).expect("backups dir");
        Self {
            _dir: dir,
            db,
            db_path,
            backups,
            saved,
        }
    }

    /// Checkpoint the WAL and return the main file's bytes plus the WAL's.
    fn live_bytes(&self) -> (Vec<u8>, Vec<u8>) {
        {
            let conn = self.db.conn.lock().expect("conn");
            let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        let mut wal = self.db_path.as_os_str().to_owned();
        wal.push("-wal");
        (
            fs::read(&self.db_path).expect("db bytes"),
            fs::read(PathBuf::from(wal)).unwrap_or_default(),
        )
    }

    fn backup_from_sql(&self, name: &str, sql: &str) -> String {
        let path = self.backups.join(name);
        let conn = Connection::open(&path).expect("open backup");
        conn.execute_batch(sql).expect("build backup");
        name.to_string()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        match self.saved.take() {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

fn v12_with_provider() -> String {
    format!(
        "{}\nINSERT INTO providers (id, app_type, name, settings_config, meta) \
             VALUES ('old', 'claude', 'Old', '{{\"env\":{{}}}}', '{{}}');",
        include_str!("../../../tests/fixtures/schema/v12.sql")
    )
}

fn backup_count(env: &Env) -> usize {
    fs::read_dir(&env.backups).expect("dir").count()
}

#[test]
#[serial]
fn fix20_failed_migration_leaves_live_db_byte_identical() {
    let env = Env::new();
    let name = env.backup_from_sql(
        "too_new.db",
        &format!("{}\nPRAGMA user_version = 9999;", v12_with_provider()),
    );
    let before = env.live_bytes();
    let files_before = backup_count(&env);

    let err = env.db.restore_from_backup(&name).expect_err("must fail");
    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "backup.restore.migration_failed",
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(env.live_bytes(), before, "live DB byte-identical");
    assert_eq!(backup_count(&env), files_before, "no safety backup taken");
    assert!(env
        .db
        .get_provider_by_id("live", "claude")
        .unwrap()
        .is_some());
}

#[test]
#[serial]
fn fix20_corrupt_backup_is_rejected_with_localized_error() {
    let env = Env::new();
    fs::write(
        env.backups.join("garbage.db"),
        b"this is not a sqlite database at all",
    )
    .expect("garbage");
    // a real database cut in half
    let good = env.backup_from_sql("good.db", &v12_with_provider());
    let bytes = fs::read(env.backups.join(&good)).expect("good bytes");
    fs::write(env.backups.join("truncated.db"), &bytes[..bytes.len() / 2]).expect("truncated");
    let before = env.live_bytes();

    for name in ["garbage.db", "truncated.db"] {
        let err = env.db.restore_from_backup(name).expect_err(name);
        match &err {
            AppError::Localized { key, message } => {
                assert_eq!(*key, "backup.restore.corrupt", "{name}: {message}");
                assert!(!message.contains("backup.restoreCorrupt"), "{message}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(env.live_bytes(), before);
}

#[test]
#[serial]
fn fix20_backup_with_trigger_is_rejected() {
    let env = Env::new();
    let name = env.backup_from_sql(
        "trigger.db",
        &format!(
            "{}\nCREATE TRIGGER t AFTER INSERT ON providers BEGIN DELETE FROM mcp_servers; END;",
            v12_with_provider()
        ),
    );
    let before = env.live_bytes();
    let err = env.db.restore_from_backup(&name).expect_err("trigger");
    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "backup.sql.import_rejected",
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(env.live_bytes(), before);
}

#[test]
#[serial]
fn fix20_v12_backup_restores_and_migrates() {
    let env = Env::new();
    let name = env.backup_from_sql("v12.db", &v12_with_provider());

    let safety = env.db.restore_from_backup(&name).expect("restore");
    assert!(!safety.is_empty(), "safety backup taken");

    let conn = env.db.conn.lock().expect("conn");
    assert_eq!(
        Database::get_user_version(&conn).unwrap(),
        crate::database::SCHEMA_VERSION
    );
    drop(conn);
    assert!(env
        .db
        .get_provider_by_id("old", "claude")
        .unwrap()
        .is_some());
    assert!(env
        .db
        .get_provider_by_id("live", "claude")
        .unwrap()
        .is_none());
    // the backup file itself is not modified by the staging
    let raw = Connection::open(env.backups.join(&name)).expect("open");
    assert_eq!(Database::get_user_version(&raw).unwrap(), 12);
}

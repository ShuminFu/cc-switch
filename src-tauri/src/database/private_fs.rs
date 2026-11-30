//! Private file permissions for the database and its backups (CCS-408).
//!
//! The database and its backups may contain API keys, so on Unix the config
//! directory is `0700` and database/WAL/SHM/backup files are `0600`. Files
//! are *created* with that mode (never chmod-after), and a startup fix-up
//! tightens files left behind by older versions. No-ops elsewhere.

use std::fs;
use std::path::Path;

use crate::error::AppError;

// Unix permission bits; unused on Windows, where ACLs apply.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) const PRIVATE_DIR_MODE: u32 = 0o700;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) const PRIVATE_FILE_MODE: u32 = 0o600;

/// `create_dir_all` that creates missing directories with mode 0700.
pub(crate) fn create_private_dir_all(path: &Path) -> Result<(), AppError> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(PRIVATE_DIR_MODE);
    }
    builder.create(path).map_err(|e| AppError::io(path, e))
}

/// Create `path` as an empty 0600 file when it does not exist yet, so that
/// SQLite (which gives WAL/SHM files the mode of the main file) and the
/// backup API write into a private file.
pub(crate) fn ensure_private_file(path: &Path) -> Result<(), AppError> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(PRIVATE_FILE_MODE);
    }
    match options.open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(AppError::io(path, e)),
    }
}

#[cfg(unix)]
fn tighten(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    let current = meta.permissions().mode() & 0o7777;
    if current & !mode != 0 {
        if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(current & mode)) {
            log::warn!("Failed to restrict permissions of {}: {e}", path.display());
        }
    }
}

/// Startup fix-up: config dir and `backups/` → 0700, database, WAL/SHM and
/// database backups → 0600. Best-effort; failures are logged.
pub(crate) fn fix_up_permissions(config_dir: &Path) {
    #[cfg(unix)]
    {
        tighten(config_dir, PRIVATE_DIR_MODE);
        for name in ["cc-switch.db", "cc-switch.db-wal", "cc-switch.db-shm"] {
            tighten(&config_dir.join(name), PRIVATE_FILE_MODE);
        }
        let backups = config_dir.join("backups");
        tighten(&backups, PRIVATE_DIR_MODE);
        if let Ok(entries) = fs::read_dir(&backups) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_backup = path
                    .extension()
                    .map(|ext| ext == "db" || ext == "json")
                    .unwrap_or(false);
                if is_backup {
                    tighten(&path, PRIVATE_FILE_MODE);
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = config_dir;
}

#[cfg(all(test, unix))]
pub(crate) fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn startup_fix_up_tightens_existing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(".cc-switch");
        fs::create_dir_all(dir.join("backups")).unwrap();
        let files = [
            dir.join("cc-switch.db"),
            dir.join("cc-switch.db-wal"),
            dir.join("cc-switch.db-shm"),
            dir.join("backups").join("db_backup_1.db"),
            dir.join("backups").join("env-backup-1.json"),
        ];
        for f in &files {
            fs::write(f, b"x").unwrap();
            fs::set_permissions(f, fs::Permissions::from_mode(0o644)).unwrap();
        }
        let other = dir.join("settings.json");
        fs::write(&other, b"{}").unwrap();
        fs::set_permissions(&other, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(dir.join("backups"), fs::Permissions::from_mode(0o755)).unwrap();

        fix_up_permissions(&dir);

        assert_eq!(mode_of(&dir), 0o700);
        assert_eq!(mode_of(&dir.join("backups")), 0o700);
        for f in &files {
            assert_eq!(mode_of(f), 0o600, "{}", f.display());
        }
        // Unrelated files are left alone.
        assert_eq!(mode_of(&other), 0o644);
    }

    #[test]
    #[serial_test::serial]
    fn database_wal_and_backups_are_created_private() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let dir = crate::config::get_app_config_dir();
        let db = crate::database::Database::init().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p', 'claude', 'P', '{}')",
                [],
            )
            .unwrap();
        }
        assert_eq!(mode_of(&dir), 0o700);
        assert_eq!(mode_of(&dir.join("cc-switch.db")), 0o600);
        for side in ["cc-switch.db-wal", "cc-switch.db-shm"] {
            let path = dir.join(side);
            if path.exists() {
                assert_eq!(mode_of(&path), 0o600, "{side}");
            }
        }
        let backup = db.backup_database_file().unwrap().unwrap();
        assert_eq!(mode_of(&backup), 0o600);
        assert_eq!(mode_of(&dir.join("backups")), 0o700);
        drop(db);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    #[test]
    fn private_creation_helpers_use_restrictive_modes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a").join("b");
        create_private_dir_all(&dir).unwrap();
        assert_eq!(mode_of(&dir), 0o700);
        let file = dir.join("x.db");
        ensure_private_file(&file).unwrap();
        assert_eq!(mode_of(&file), 0o600);
        // Existing files are left untouched.
        fs::write(&file, b"data").unwrap();
        ensure_private_file(&file).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"data");
    }
}

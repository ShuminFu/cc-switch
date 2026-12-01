//! Cross-process lock between the app and `cc-switch --direct` (CCS-1022).
//!
//! Every in-app lock (switch, history, sync, settings) is in-process. A CLI
//! in direct mode opens the same database, live files and `settings.json`
//! from another process, so the running app holds an advisory lock on
//! `~/.cc-switch/.lock` for its whole lifetime and direct mode refuses to run
//! while someone else holds it. Two direct-mode CLIs exclude each other the
//! same way. The lock is released by the OS when its holder exits, so a
//! crash never leaves it stuck.

use std::fs::File;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use fs4::{FileExt, TryLockError};

const LOCK_FILE: &str = ".lock";

/// Path of the lock file.
pub fn lock_path() -> PathBuf {
    crate::config::get_app_config_dir().join(LOCK_FILE)
}

/// A held lock; released when dropped (or when the process exits).
#[derive(Debug)]
pub struct ProcessLock {
    _file: File,
}

/// Takes the lock without waiting. `Ok(None)`: another process (or another
/// handle in this process) holds it.
pub fn try_acquire() -> std::io::Result<Option<ProcessLock>> {
    let path = lock_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)?;
    // Fully qualified: `std::fs::File::try_lock` is newer than the MSRV.
    match FileExt::try_lock(&file) {
        Ok(()) => Ok(Some(ProcessLock { _file: file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Error shown by direct mode while the lock is taken.
pub fn held_elsewhere_message() -> String {
    format!(
        "The cc-switch app (or another `cc-switch --direct`) is running and holds {}. \
         Run the command without --direct so it goes through the app, or close the app first.",
        lock_path().display()
    )
}

static APP_LOCK: OnceLock<Mutex<Option<ProcessLock>>> = OnceLock::new();

/// Called once by the running app: takes the lock, or keeps retrying in the
/// background while a direct-mode CLI still holds it.
pub fn hold_for_app() {
    let slot = APP_LOCK.get_or_init(|| Mutex::new(None));
    if slot.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("cc-switch-process-lock".into())
        .spawn(move || loop {
            match try_acquire() {
                Ok(Some(lock)) => {
                    log::info!("Holding {}", lock_path().display());
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(lock);
                    return;
                }
                Ok(None) => std::thread::sleep(Duration::from_secs(1)),
                Err(e) => {
                    log::warn!("Cannot take {}: {e}", lock_path().display());
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("Cannot start the process lock thread: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn second_handle_is_refused_until_the_first_is_dropped() {
        let home = tempfile::tempdir().unwrap();
        let old = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let first = try_acquire().unwrap().expect("free lock");
        assert!(try_acquire().unwrap().is_none(), "held by the first handle");
        assert!(held_elsewhere_message().contains(".lock"));
        drop(first);
        assert!(try_acquire().unwrap().is_some(), "released on drop");

        match old {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

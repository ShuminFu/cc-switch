//! Portable mode (PL-09).
//!
//! A `portable.ini` (or an empty `portable` file) next to the executable
//! switches CC Switch into portable mode: everything CC Switch owns — the
//! database, `settings.json`, backups, trash, the catalog cache, logs, the
//! local API socket, the WebView profile and the window state — lives in a
//! `data` folder beside the executable instead of the user profile, so the
//! whole install can be carried on a USB stick. The OS keychain is disabled
//! (a keychain entry would stay behind on the host machine); secrets are kept
//! in the portable database and the settings page explains why.
//!
//! Live configs of the managed CLIs (`~/.claude`, `~/.codex`, ...) still live
//! in the home directory: the CLIs read them there.

use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Marker files that enable portable mode when found next to the executable.
pub const MARKERS: [&str; 2] = ["portable.ini", "portable"];
/// Folder beside the executable that holds all portable data.
pub const DATA_DIR: &str = "data";
/// `SecretStatus::reason` reported while portable mode disables the keychain.
pub const KEYCHAIN_DISABLED_REASON: &str = "portable";

/// The portable data directory for an executable living in `exe_dir`.
pub fn detect(exe_dir: &Path) -> Option<PathBuf> {
    MARKERS
        .iter()
        .any(|m| exe_dir.join(m).is_file())
        .then(|| exe_dir.join(DATA_DIR))
}

fn slot() -> &'static RwLock<Option<Option<PathBuf>>> {
    static SLOT: OnceLock<RwLock<Option<Option<PathBuf>>>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(None))
}

fn detect_from_current_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Resolve symlinks (e.g. a CLI linked into ~/.local/bin) so the marker is
    // looked up next to the real binary.
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    detect(exe.parent()?)
}

/// The portable data directory, or `None` when CC Switch runs installed.
/// Detected once per process.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(cached) = slot().read().ok().and_then(|g| g.clone()) {
        return cached;
    }
    // Tests never look at the test binary's directory: they opt in explicitly.
    let detected = if cfg!(test) {
        None
    } else {
        detect_from_current_exe()
    };
    if let Ok(mut guard) = slot().write() {
        guard.get_or_insert(detected).clone()
    } else {
        detected
    }
}

pub fn is_portable() -> bool {
    data_dir().is_some()
}

/// Force portable mode on/off (tests only; serialize the caller).
#[cfg(test)]
pub fn set_for_tests(dir: Option<PathBuf>) {
    if let Ok(mut guard) = slot().write() {
        *guard = Some(dir);
    }
}

/// Redirect per-user state that Tauri / the WebView would otherwise put in the
/// user profile. Must run before the Tauri builder starts.
pub fn apply_process_env() {
    let Some(dir) = data_dir() else {
        return;
    };
    log::info!("Portable mode: data in {}", dir.display());
    #[cfg(target_os = "windows")]
    {
        // WebView2 keeps its profile in %LOCALAPPDATA%\<identifier> otherwise.
        if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.join("webview"));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = dir;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn marker_next_to_executable_enables_portable_mode() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(detect(dir.path()), None);
        std::fs::write(dir.path().join("portable.ini"), "portable=true\n").unwrap();
        assert_eq!(detect(dir.path()), Some(dir.path().join(DATA_DIR)));

        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("portable"), "").unwrap();
        assert_eq!(detect(other.path()), Some(other.path().join(DATA_DIR)));

        // A directory named like the marker does not count.
        let third = tempfile::tempdir().unwrap();
        std::fs::create_dir(third.path().join("portable")).unwrap();
        assert_eq!(detect(third.path()), None);
    }

    /// Everything CC Switch writes in portable mode stays beside the
    /// executable: nothing appears in the (fake) home directory.
    #[test]
    #[serial]
    fn portable_mode_writes_nothing_to_the_home_dir() {
        let home = tempfile::tempdir().unwrap();
        let exe_dir = tempfile::tempdir().unwrap();
        std::fs::write(exe_dir.path().join("portable.ini"), "portable=true\n").unwrap();
        let data = detect(exe_dir.path()).unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        set_for_tests(Some(data.clone()));

        let result = std::panic::catch_unwind(|| {
            assert_eq!(crate::config::get_app_config_dir(), data);
            assert_eq!(crate::config::cc_switch_data_dir(), data);

            crate::secrets::init_from_settings_file();
            let status = crate::secrets::status();
            assert!(!status.available);
            assert_eq!(status.reason.as_deref(), Some(KEYCHAIN_DISABLED_REASON));

            let db = crate::database::Database::init().expect("db in portable dir");
            drop(db);
            let mut settings = crate::settings::get_settings();
            settings.language = Some("en".into());
            crate::settings::update_settings(settings).expect("save settings");
            std::fs::create_dir_all(crate::services::trash::trash_dir()).unwrap();
            crate::local_api::write_discovery_for_tests().expect("local api discovery");

            assert!(data.join("cc-switch.db").is_file());
            assert!(data.join("settings.json").is_file());
            assert!(data.join("trash").is_dir());
            let leaked: Vec<_> = walk(home.path());
            assert!(leaked.is_empty(), "files written to home: {leaked:?}");
        });

        set_for_tests(None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path));
            }
            out.push(path);
        }
        out
    }
}

//! Shared test helpers.

use std::env;

use tempfile::TempDir;

/// A temporary `HOME` / `USERPROFILE` / `CC_SWITCH_TEST_HOME` (use with
/// `#[serial]`); the previous values and settings come back on drop.
pub(crate) struct TestHome {
    pub dir: TempDir,
    saved: Vec<(&'static str, Option<String>)>,
}

const VARS: [&str; 3] = ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"];

impl TestHome {
    pub fn new() -> Self {
        let dir = TempDir::new().expect("temp home");
        let saved = VARS.iter().map(|k| (*k, env::var(k).ok())).collect();
        for k in VARS {
            env::set_var(k, dir.path());
        }
        let _ = crate::settings::reload_settings();
        Self { dir, saved }
    }

    pub fn path(&self) -> &std::path::Path {
        self.dir.path()
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        for (k, v) in &self.saved {
            match v {
                Some(v) => env::set_var(k, v),
                None => env::remove_var(k),
            }
        }
        let _ = crate::settings::reload_settings();
    }
}

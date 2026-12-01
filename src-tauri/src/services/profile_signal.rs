//! FEAT-10: `cc-switch profile apply` (CLI) → running app notification.
//!
//! The CLI applies a project in its own short-lived process, so a running
//! app instance would keep showing stale providers / tray entries and keep
//! its proxy running. After applying, the CLI writes a small signal file
//! next to the database; the running app polls it (one `stat` per second),
//! reloads `settings.json` (current providers changed on disk), stops the
//! proxy when the apply left no takeover active (`should_stop_proxy`, the
//! same rule as the GUI apply) and emits the usual `provider-switched` /
//! `profile-applied` events so the UI and tray refresh.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::store::AppState;

const SIGNAL_FILE: &str = "profile-applied.signal.json";

/// What the CLI applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileAppliedSignal {
    /// Unique per CLI run, so the same signal is handled once.
    pub nonce: String,
    pub profile_id: String,
    /// Project groups (`ProfileScope::as_str`) that were applied.
    pub scopes: Vec<String>,
    /// No takeover is active any more: the running app should stop its proxy.
    pub stop_proxy: bool,
}

impl ProfileAppliedSignal {
    pub fn new(profile_id: &str, scopes: Vec<String>, stop_proxy: bool) -> Self {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        // The counter keeps nonces unique even when the clock's resolution
        // (microseconds on macOS) gives two signals the same timestamp.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            nonce: format!("{}-{nanos}-{seq}", std::process::id()),
            profile_id: profile_id.to_string(),
            scopes,
            stop_proxy,
        }
    }
}

pub fn signal_path() -> PathBuf {
    crate::config::get_app_config_dir().join(SIGNAL_FILE)
}

/// Publish `signal` for a running app instance (CLI side).
pub fn publish(signal: &ProfileAppliedSignal) -> Result<(), AppError> {
    let path = signal_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let json = serde_json::to_vec(signal).map_err(|e| {
        AppError::from(crate::domain_err!(
            crate::services::error::ServiceErrorKind::Serialize,
            "profile.signalSerializeFailed",
            e
        ))
    })?;
    crate::config::atomic_write(&path, &json)
}

fn read_signal() -> Option<ProfileAppliedSignal> {
    let text = std::fs::read_to_string(signal_path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// App side: yields each newly published signal once. A signal that already
/// existed when the watcher was created is ignored (it predates this run).
pub struct SignalWatcher {
    last_nonce: Option<String>,
}

impl SignalWatcher {
    pub fn new() -> Self {
        Self {
            last_nonce: read_signal().map(|s| s.nonce),
        }
    }

    /// The new signal, if one was published since the last poll.
    ///
    /// Decided by the nonce alone: the file is tiny and polled once a second,
    /// and an mtime check would miss a rewrite within the filesystem's
    /// timestamp granularity (two CLI applies in quick succession).
    pub fn poll(&mut self) -> Option<ProfileAppliedSignal> {
        let signal = read_signal()?;
        if self.last_nonce.as_deref() == Some(signal.nonce.as_str()) {
            return None;
        }
        self.last_nonce = Some(signal.nonce.clone());
        Some(signal)
    }
}

impl Default for SignalWatcher {
    fn default() -> Self {
        Self::new()
    }
}

/// App side: bring the running instance in line with what the CLI applied.
/// Returns whether the proxy was stopped.
pub async fn handle_signal(state: &AppState, signal: &ProfileAppliedSignal) -> bool {
    // The CLI wrote the new current providers to settings.json.
    if let Err(e) = crate::settings::reload_settings() {
        log::warn!("[Profile] 重新加载设置失败: {e}");
    }
    if !signal.stop_proxy || !state.proxy_service.is_running().await {
        return false;
    }
    // Re-check: something may have enabled a takeover since the CLI ran.
    if state.db.is_live_takeover_active_sync() {
        return false;
    }
    match state.proxy_service.stop().await {
        Ok(()) => true,
        Err(e) => {
            log::warn!("[Profile] 命令行切换项目后停止代理失败: {e}");
            false
        }
    }
}

/// Start polling for CLI signals in the running app.
pub fn spawn_watcher(app_handle: tauri::AppHandle) {
    use tauri::Manager;
    let spawned = std::thread::Builder::new()
        .name("profile-signal".into())
        .spawn(move || {
            let mut watcher = SignalWatcher::new();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(signal) = watcher.poll() else {
                    continue;
                };
                log::info!(
                    "[Profile] 命令行已应用项目 {}（{:?}），刷新界面",
                    signal.profile_id,
                    signal.scopes
                );
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<AppState>();
                    handle_signal(&state, &signal).await;
                    for scope in &signal.scopes {
                        match crate::services::profile::ProfileScope::parse(scope) {
                            Ok(scope) => crate::commands::emit_profile_apply_events(
                                &handle,
                                &state,
                                &signal.profile_id,
                                scope,
                            ),
                            Err(e) => log::warn!("[Profile] 未知项目分组 {scope}: {e}"),
                        }
                    }
                });
            }
        });
    if let Err(e) = spawned {
        log::warn!("[Profile] 无法启动命令行信号监听: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    struct Home {
        _dir: tempfile::TempDir,
        prev: Option<std::ffi::OsString>,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { _dir: dir, prev }
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            match self.prev.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[test]
    #[serial]
    fn watcher_yields_each_published_signal_once() {
        let _home = Home::new();
        // A signal left over from an earlier run is not replayed.
        publish(&ProfileAppliedSignal::new(
            "old",
            vec!["claude".into()],
            false,
        ))
        .unwrap();
        let mut watcher = SignalWatcher::new();
        assert_eq!(watcher.poll(), None);

        let first = ProfileAppliedSignal::new("p1", vec!["claude".into(), "codex".into()], true);
        publish(&first).unwrap();
        assert_eq!(watcher.poll(), Some(first));
        assert_eq!(watcher.poll(), None, "handled once");

        // A rewrite right away (same mtime tick on coarse filesystems) is
        // still seen: only the nonce decides.
        let second = ProfileAppliedSignal::new("p2", vec!["codex".into()], false);
        assert_ne!(second.nonce, watcher.last_nonce.clone().unwrap());
        publish(&second).unwrap();
        assert_eq!(watcher.poll(), Some(second));
    }

    #[tokio::test]
    #[serial]
    async fn handle_signal_reloads_settings_and_leaves_stopped_proxy_alone() {
        let _home = Home::new();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        // The CLI changed the current provider on disk.
        use crate::apps::PerApp;
        let mut on_disk = crate::settings::get_settings();
        *on_disk
            .current_providers
            .slot_mut(&crate::app_config::AppType::Claude) = Some("from-cli".into());
        std::fs::create_dir_all(crate::settings::settings_file_path().parent().unwrap()).unwrap();
        std::fs::write(
            crate::settings::settings_file_path(),
            serde_json::to_string(&on_disk).unwrap(),
        )
        .unwrap();
        let signal = ProfileAppliedSignal::new("p1", vec!["claude".into()], true);
        // No proxy runs: nothing to stop.
        assert!(!handle_signal(&state, &signal).await);
        assert_eq!(
            crate::settings::get_current_provider(&crate::app_config::AppType::Claude).as_deref(),
            Some("from-cli"),
            "settings were reloaded from disk"
        );
        crate::settings::reload_settings().ok();
    }

    /// `should_stop_proxy` from the CLI stops the proxy of the running app,
    /// like the GUI apply.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial]
    async fn handle_signal_stops_the_running_proxy_when_asked() {
        let _home = crate::proxy::test_upstream::TestHome::new();
        let db = crate::proxy::test_upstream::db_with_claude_providers(&[]).await;
        let state = AppState::new(db);
        state.proxy_service.start().await.expect("start proxy");
        assert!(state.proxy_service.is_running().await);

        let keep = ProfileAppliedSignal::new("p1", vec!["claude".into()], false);
        assert!(!handle_signal(&state, &keep).await);
        assert!(state.proxy_service.is_running().await, "not asked to stop");

        let stop = ProfileAppliedSignal::new("p1", vec!["claude".into()], true);
        assert!(handle_signal(&state, &stop).await);
        assert!(!state.proxy_service.is_running().await);
    }
}

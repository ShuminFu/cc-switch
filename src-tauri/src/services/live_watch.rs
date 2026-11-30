//! Live-config drift detection (UX-08).
//!
//! Watches the live config files of the switchable apps (notify crate,
//! parent directories, debounced) and reports when one diverges from what CC
//! Switch expects. CC Switch's own writes are recognised through
//! write-generation tracking: `config::atomic_write` / `delete_file` record a
//! fingerprint of every file they write ([`crate::config::own_writes`]), so a
//! change whose content matches our last write is never reported.
//!
//! The UI shows a banner with "keep mine" (import the edited live config into
//! the current provider) or "restore" (rewrite the live config from the
//! provider); both go through [`resolve`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use crate::app_config::AppType;
use crate::config::own_writes;
use crate::error::AppError;
use crate::services::ProviderService;
use crate::store::AppState;

/// Event sent to the UI when a live config drifts.
pub const EVENT_LIVE_CONFIG_DRIFT: &str = "live-config-drift";

/// Quiet period before a burst of file events is evaluated.
pub const DEBOUNCE: Duration = Duration::from_millis(750);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct LiveDrift {
    pub app: String,
    pub path: String,
    /// The file was deleted rather than edited.
    pub deleted: bool,
}

/// Decides whether a file's current content is drift (pure, unit-tested).
#[derive(Debug, Default)]
pub struct DriftDetector {
    /// Accepted fingerprint per path (`None` = file absent).
    baseline: HashMap<PathBuf, Option<u64>>,
}

impl DriftDetector {
    /// Accept `content` as the expected state of `path`.
    pub fn accept(&mut self, path: &Path, content: Option<&[u8]>) {
        self.baseline
            .insert(path.to_path_buf(), content.map(own_writes::fingerprint));
    }

    /// `true` when `content` is neither the accepted state nor what CC Switch
    /// itself last wrote. CC Switch's own writes become the new baseline.
    pub fn check(&mut self, path: &Path, content: Option<&[u8]>) -> bool {
        let current = content.map(own_writes::fingerprint);
        if own_writes::last(path) == Some(current) {
            self.baseline.insert(path.to_path_buf(), current);
            return false;
        }
        match self.baseline.get(path) {
            Some(expected) => *expected != current,
            // Never seen: accept silently (e.g. a file created by the CLI).
            None => {
                self.baseline.insert(path.to_path_buf(), current);
                false
            }
        }
    }
}

struct DriftState {
    detector: DriftDetector,
    pending: Vec<LiveDrift>,
}

static STATE: Mutex<Option<DriftState>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut DriftState) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(|| DriftState {
        detector: DriftDetector::default(),
        pending: Vec::new(),
    });
    f(state)
}

/// The live files of the apps whose live config is owned by one provider.
pub fn watched_files() -> Vec<(AppType, PathBuf)> {
    vec![
        (AppType::Claude, crate::config::get_claude_settings_path()),
        (AppType::Codex, crate::codex_config::get_codex_config_path()),
        (AppType::Codex, crate::codex_config::get_codex_auth_path()),
        (AppType::Gemini, crate::gemini_config::get_gemini_env_path()),
        (
            AppType::Gemini,
            crate::gemini_config::get_gemini_settings_path(),
        ),
        (
            AppType::GrokBuild,
            crate::grok_config::get_grok_config_path(),
        ),
    ]
}

fn read(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// Handle to a running watcher; dropping it stops watching.
pub struct WatchHandle {
    _watcher: notify::RecommendedWatcher,
}

/// Watch `files` and call `on_drift` (debounced) for every drifted file.
/// The current content of each file becomes the baseline.
pub fn spawn(
    files: Vec<(AppType, PathBuf)>,
    debounce: Duration,
    on_drift: impl Fn(LiveDrift) + Send + 'static,
) -> Result<WatchHandle, AppError> {
    use notify::{RecursiveMode, Watcher};

    with_state(|s| {
        for (_, path) in &files {
            s.detector.accept(path, read(path).as_deref());
        }
    });

    let by_path: HashMap<PathBuf, AppType> =
        files.iter().map(|(a, p)| (p.clone(), a.clone())).collect();
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let watched: HashSet<PathBuf> = by_path.keys().cloned().collect();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            for path in event.paths {
                if watched.contains(&path) {
                    let _ = tx.send(path);
                }
            }
        }
    })
    .map_err(|e| AppError::Message(format!("live watcher: {e}")))?;

    let mut dirs: HashSet<PathBuf> = HashSet::new();
    for (_, path) in &files {
        if let Some(dir) = path.parent() {
            if dir.is_dir() && dirs.insert(dir.to_path_buf()) {
                if let Err(e) = watcher.watch(dir, RecursiveMode::NonRecursive) {
                    log::debug!("live watcher: cannot watch {}: {e}", dir.display());
                }
            }
        }
    }

    std::thread::Builder::new()
        .name("live-config-watch".into())
        .spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut batch: HashSet<PathBuf> = HashSet::from([first]);
                // Debounce: keep collecting until the files are quiet.
                while let Ok(p) = rx.recv_timeout(debounce) {
                    batch.insert(p);
                }
                for path in batch {
                    let content = read(&path);
                    let drifted = with_state(|s| s.detector.check(&path, content.as_deref()));
                    if !drifted {
                        continue;
                    }
                    let Some(app) = by_path.get(&path) else {
                        continue;
                    };
                    let drift = LiveDrift {
                        app: app.as_str().to_string(),
                        path: path.display().to_string(),
                        deleted: content.is_none(),
                    };
                    with_state(|s| {
                        s.pending.retain(|d| d.path != drift.path);
                        s.pending.push(drift.clone());
                    });
                    on_drift(drift);
                }
            }
        })
        .map_err(|e| AppError::Message(format!("live watcher thread: {e}")))?;

    Ok(WatchHandle { _watcher: watcher })
}

static RUNNING: Mutex<Option<WatchHandle>> = Mutex::new(None);

/// Start watching for the running app (emits [`EVENT_LIVE_CONFIG_DRIFT`]).
/// The watcher lives for the rest of the process.
pub fn start(handle: tauri::AppHandle) {
    use tauri::Emitter;
    match spawn(watched_files(), DEBOUNCE, move |drift| {
        log::info!("Live config drift detected: {} ({})", drift.path, drift.app);
        if let Err(e) = handle.emit(EVENT_LIVE_CONFIG_DRIFT, &drift) {
            log::warn!("emit {EVENT_LIVE_CONFIG_DRIFT} failed: {e}");
        }
    }) {
        Ok(h) => *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(h),
        Err(e) => log::warn!("Live config drift detection disabled: {e}"),
    }
}

/// Drifts not yet resolved.
pub fn pending() -> Vec<LiveDrift> {
    with_state(|s| s.pending.clone())
}

fn accept_app(app: &AppType) {
    let files: Vec<PathBuf> = watched_files()
        .into_iter()
        .filter(|(a, _)| a == app)
        .map(|(_, p)| p)
        .collect();
    with_state(|s| {
        for path in &files {
            s.detector.accept(path, read(path).as_deref());
        }
        s.pending.retain(|d| d.app != app.as_str());
    });
}

/// How the user resolved a drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriftAction {
    /// Import the edited live config into the current provider.
    KeepMine,
    /// Rewrite the live config from the current provider.
    Restore,
    /// Accept the edit without importing it.
    Dismiss,
}

impl std::str::FromStr for DriftAction {
    type Err = AppError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "keep" => Ok(Self::KeepMine),
            "restore" => Ok(Self::Restore),
            "dismiss" => Ok(Self::Dismiss),
            other => Err(AppError::InvalidInput(format!(
                "unknown drift action: {other}"
            ))),
        }
    }
}

pub fn resolve(state: &AppState, app: AppType, action: DriftAction) -> Result<(), AppError> {
    match action {
        DriftAction::KeepMine => {
            let current = crate::settings::get_effective_current_provider(&state.db, &app)?
                .ok_or_else(|| AppError::Message("no current provider".into()))?;
            let mut provider = state
                .db
                .get_provider_by_id(&current, app.as_str())?
                .ok_or_else(|| AppError::Message(format!("provider {current} not found")))?;
            let live = crate::services::provider::read_live_settings(app.clone())?;
            provider.settings_config =
                crate::services::provider::strip_common_config_from_live_settings(
                    state.db.as_ref(),
                    &app,
                    &provider,
                    live,
                );
            state.db.save_provider(app.as_str(), &provider)?;
        }
        DriftAction::Restore => {
            ProviderService::sync_current_provider_for_app(state, app.clone())?;
        }
        DriftAction::Dismiss => {}
    }
    accept_app(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    #[serial]
    fn own_writes_are_not_drift_but_user_edits_are() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut d = DriftDetector::default();
        d.accept(&path, Some(b"{}"));

        // CC Switch writes: recorded, so not drift, and becomes the baseline.
        crate::config::atomic_write(&path, b"{\"a\":1}").unwrap();
        assert!(!d.check(&path, read(&path).as_deref()));

        // A user edit is drift.
        std::fs::write(&path, b"{\"a\":2}").unwrap();
        assert!(d.check(&path, read(&path).as_deref()));
        // Accepting it clears the drift.
        d.accept(&path, read(&path).as_deref());
        assert!(!d.check(&path, read(&path).as_deref()));

        // Deleting the file by hand is drift too.
        std::fs::remove_file(&path).unwrap();
        assert!(d.check(&path, None));
    }

    #[test]
    #[serial]
    fn watcher_reports_only_external_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        crate::config::atomic_write(&path, b"model = \"a\"\n").unwrap();

        let (tx, rx) = mpsc::channel::<LiveDrift>();
        let tx = Mutex::new(tx);
        let _handle = spawn(
            vec![(AppType::Codex, path.clone())],
            Duration::from_millis(150),
            move |d| {
                let _ = tx.lock().unwrap().send(d);
            },
        )
        .unwrap();

        // Several own writes in a burst: no event.
        for i in 0..3 {
            crate::config::atomic_write(&path, format!("model = \"own{i}\"\n").as_bytes()).unwrap();
        }
        assert!(
            rx.recv_timeout(Duration::from_millis(1200)).is_err(),
            "own writes must not be reported"
        );

        // An external edit is reported once (debounced).
        std::fs::write(&path, b"model = \"mine\"\n").unwrap();
        std::fs::write(&path, b"model = \"mine2\"\n").unwrap();
        let drift = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("drift event");
        assert_eq!(drift.app, "codex");
        assert_eq!(drift.path, path.display().to_string());
        assert!(pending().iter().any(|p| p.path == drift.path));
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err());
    }
}

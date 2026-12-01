//! Switch history timeline with diff and one-click revert (CCS-715).
//!
//! Every provider switch that changes an app's live files records an entry
//! (time, app, from → to, and per file the content before and after the
//! switch). Contents are stored once each, content-addressed, in a
//! [`BackupStore`] namespace (`~/.cc-switch/switch-history/blobs/`, 0600);
//! the entries live in `~/.cc-switch/switch-history/history.json`, so the
//! timeline survives restarts. Retention (number of entries kept) is the
//! `switchHistoryRetain` setting; blobs no entry references are deleted.
//!
//! Reverting restores the files of an entry byte for byte to their state
//! right before or right after that switch, points the app's current
//! provider at the matching provider and is itself recorded, so it can be
//! undone too.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::backup_store::BackupStore;
use crate::error::AppError;
use crate::store::AppState;

/// Default number of entries kept.
pub const DEFAULT_RETAIN: usize = 50;
const MAX_RETAIN: usize = 1000;
const INDEX_FILE: &str = "history.json";
const BLOB_EXT: &str = "blob";

static HISTORY_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchHistoryFile {
    pub path: String,
    /// Blob of the content before the switch (`None`: the file did not exist).
    pub before_id: Option<String>,
    /// Blob of the content after the switch (`None`: the file was deleted).
    pub after_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SwitchHistoryKind {
    Switch,
    Revert,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchHistoryEntry {
    pub id: String,
    pub app: String,
    /// Milliseconds since the Unix epoch.
    pub at: i64,
    pub kind: SwitchHistoryKind,
    pub from_id: Option<String>,
    pub from_name: Option<String>,
    pub to_id: Option<String>,
    pub to_name: Option<String>,
    pub files: Vec<SwitchHistoryFile>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchHistoryFileDiff {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub diff: String,
}

/// Which side of an entry to go back to.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RevertTarget {
    /// The files as they were right before the switch.
    Before,
    /// The files as they were right after the switch.
    After,
}

/// Contents of the tracked files at one point in time.
#[derive(Debug, Clone)]
pub struct FilesState(Vec<(PathBuf, Option<Vec<u8>>)>);

impl FilesState {
    pub fn capture(paths: &[PathBuf]) -> Self {
        Self(
            paths
                .iter()
                .map(|p| (p.clone(), std::fs::read(p).ok()))
                .collect(),
        )
    }
}

/// The history store (one directory).
pub struct SwitchHistory {
    dir: PathBuf,
}

impl SwitchHistory {
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn default_store() -> Self {
        Self::at(crate::config::get_app_config_dir().join("switch-history"))
    }

    fn blobs(&self) -> BackupStore {
        BackupStore::at("switch-history", self.dir.join("blobs"))
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join(INDEX_FILE)
    }

    fn load(&self) -> Vec<SwitchHistoryEntry> {
        std::fs::read_to_string(self.index_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save(&self, entries: &[SwitchHistoryEntry]) -> Result<(), AppError> {
        crate::database::private_fs::create_private_dir_all(&self.dir)?;
        let json = serde_json::to_vec_pretty(entries)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        crate::config::atomic_write_with_mode(&self.index_path(), &json, 0o600)
    }

    /// Stores `bytes` once (content-addressed) and returns its blob id.
    fn put_blob(&self, bytes: &[u8]) -> Result<String, AppError> {
        let hash = format!("{:x}", Sha256::digest(bytes));
        let series = format!("{}.", &hash[..32]);
        let store = self.blobs();
        if let Some(existing) = store.list(&series, BLOB_EXT).into_iter().next() {
            if store.read(&existing.id).ok().as_deref() == Some(bytes) {
                return Ok(existing.id);
            }
        }
        Ok(store
            .save_with_retain(&series, BLOB_EXT, bytes, usize::MAX)?
            .id)
    }

    fn read_blob(&self, id: &str) -> Result<Vec<u8>, AppError> {
        self.blobs().read(id)
    }

    /// Entries, newest first, optionally of one app.
    pub fn list(&self, app: Option<&str>) -> Vec<SwitchHistoryEntry> {
        let mut entries = self.load();
        entries.reverse();
        entries.retain(|e| app.is_none_or(|a| e.app == a));
        entries
    }

    pub fn get(&self, id: &str) -> Option<SwitchHistoryEntry> {
        self.load().into_iter().find(|e| e.id == id)
    }

    /// Records the change from `before` to `after` (same paths, same order).
    /// Returns `None` when no file changed.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        app: &str,
        kind: SwitchHistoryKind,
        from: (Option<String>, Option<String>),
        to: (Option<String>, Option<String>),
        before: &FilesState,
        after: &FilesState,
        retain: usize,
    ) -> Result<Option<SwitchHistoryEntry>, AppError> {
        let _guard = HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut files = Vec::new();
        for ((path, old), (_, new)) in before.0.iter().zip(after.0.iter()) {
            if old == new {
                continue;
            }
            files.push(SwitchHistoryFile {
                path: path.to_string_lossy().to_string(),
                before_id: old.as_deref().map(|b| self.put_blob(b)).transpose()?,
                after_id: new.as_deref().map(|b| self.put_blob(b)).transpose()?,
            });
        }
        if files.is_empty() {
            return Ok(None);
        }
        let now = chrono::Utc::now();
        let entry = SwitchHistoryEntry {
            id: format!(
                "{}-{}",
                now.timestamp_millis(),
                &uuid::Uuid::new_v4().simple().to_string()[..8]
            ),
            app: app.to_string(),
            at: now.timestamp_millis(),
            kind,
            from_id: from.0,
            from_name: from.1,
            to_id: to.0,
            to_name: to.1,
            files,
        };
        let mut entries = self.load();
        entries.push(entry.clone());
        let retain = retain.clamp(1, MAX_RETAIN);
        if entries.len() > retain {
            let excess = entries.len() - retain;
            entries.drain(..excess);
        }
        self.save(&entries)?;
        self.collect_garbage(&entries);
        Ok(Some(entry))
    }

    /// Deletes blobs no entry references any more.
    fn collect_garbage(&self, entries: &[SwitchHistoryEntry]) {
        let referenced: BTreeSet<&str> = entries
            .iter()
            .flat_map(|e| e.files.iter())
            .flat_map(|f| [f.before_id.as_deref(), f.after_id.as_deref()])
            .flatten()
            .collect();
        let Ok(read) = std::fs::read_dir(self.dir.join("blobs")) else {
            return;
        };
        let store = self.blobs();
        for name in read
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
        {
            if name.ends_with(&format!(".{BLOB_EXT}")) && !referenced.contains(name.as_str()) {
                if let Err(err) = store.remove(&name) {
                    log::warn!("Failed to delete switch-history blob {name}: {err}");
                }
            }
        }
    }

    /// Per-file before/after text and unified diff of an entry.
    pub fn diff(&self, id: &str) -> Result<Vec<SwitchHistoryFileDiff>, AppError> {
        let entry = self.get(id).ok_or_else(|| not_found(id))?;
        let text = |blob: &Option<String>| -> Result<Option<String>, AppError> {
            blob.as_deref()
                .map(|b| {
                    self.read_blob(b)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                })
                .transpose()
        };
        entry
            .files
            .iter()
            .map(|file| {
                let before = text(&file.before_id)?;
                let after = text(&file.after_id)?;
                let diff = crate::services::provider::unified_diff(
                    &file.path,
                    before.as_deref().unwrap_or(""),
                    after.as_deref().unwrap_or(""),
                );
                Ok(SwitchHistoryFileDiff {
                    path: file.path.clone(),
                    before,
                    after,
                    diff,
                })
            })
            .collect()
    }

    /// Writes the files of entry `id` back to `target` (byte-identical) and
    /// returns the paths in the entry.
    pub fn restore_files(&self, id: &str, target: RevertTarget) -> Result<Vec<PathBuf>, AppError> {
        let entry = self.get(id).ok_or_else(|| not_found(id))?;
        // Read every blob first: a missing blob must not leave the files
        // half reverted.
        let mut planned = Vec::new();
        for file in &entry.files {
            let blob = match target {
                RevertTarget::Before => &file.before_id,
                RevertTarget::After => &file.after_id,
            };
            let content = blob.as_deref().map(|b| self.read_blob(b)).transpose()?;
            planned.push((PathBuf::from(&file.path), content));
        }
        let paths: Vec<PathBuf> = planned.iter().map(|(p, _)| p.clone()).collect();
        let snapshot = crate::config::FilesSnapshot::capture(&paths)?;
        for (path, content) in &planned {
            let result = match content {
                Some(bytes) => write_restored(path, bytes),
                None => match std::fs::remove_file(path) {
                    Ok(()) => Ok(()),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(err) => Err(AppError::io(path, err)),
                },
            };
            if let Err(err) = result {
                if let Err(undo) = snapshot.restore() {
                    log::error!("Failed to undo a partial revert: {undo}");
                }
                return Err(err);
            }
        }
        Ok(paths)
    }
}

fn write_restored(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    crate::config::atomic_write(path, bytes)
}

fn not_found(id: &str) -> AppError {
    AppError::localized(
        "switch_history.not_found",
        format!("切换历史记录 {id} 不存在"),
        format!("Switch history entry {id} not found"),
    )
}

/// Number of entries kept (setting `switchHistoryRetain`).
pub fn retain_count() -> usize {
    crate::settings::get_settings()
        .switch_history_retain
        .map(|n| n as usize)
        .unwrap_or(DEFAULT_RETAIN)
        .clamp(1, MAX_RETAIN)
}

fn provider_name(state: &AppState, app: &AppType, id: Option<&str>) -> Option<String> {
    let id = id?;
    state
        .db
        .get_provider_by_id(id, app.as_str())
        .ok()
        .flatten()
        .map(|p| p.name)
}

/// Records a switch of `app` from `from` to `to` (no-op in a dry run).
pub(crate) fn record_switch(
    state: &AppState,
    app: &AppType,
    from: Option<&str>,
    to: &str,
    before: &FilesState,
    after: &FilesState,
) {
    if crate::dry_run::active() {
        return;
    }
    let result = SwitchHistory::default_store().record(
        app.as_str(),
        SwitchHistoryKind::Switch,
        (from.map(str::to_string), provider_name(state, app, from)),
        (Some(to.to_string()), provider_name(state, app, Some(to))),
        before,
        after,
        retain_count(),
    );
    if let Err(err) = result {
        log::warn!(
            "Failed to record the {} switch in the history: {err}",
            app.as_str()
        );
    }
}

/// Live files of `app` the history tracks.
pub(crate) fn tracked_paths(app: &AppType) -> Vec<PathBuf> {
    crate::services::provider::adapters::adapter_for(app).live_paths()
}

/// Reverts entry `id` (CCS-715): restores its files, points the app's
/// current provider at the provider of that point and records the revert.
pub async fn revert(
    state: &AppState,
    id: &str,
    target: RevertTarget,
) -> Result<SwitchHistoryEntry, AppError> {
    let history = SwitchHistory::default_store();
    let entry = history.get(id).ok_or_else(|| not_found(id))?;
    let app: AppType = entry.app.parse()?;
    let _switch_guard = state.proxy_service.lock_switch_for_app(app.as_str()).await;

    let taken_over = state
        .db
        .get_live_backup(app.as_str())
        .await
        .ok()
        .flatten()
        .is_some()
        || state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app);
    if taken_over {
        return Err(AppError::localized(
            "switch_history.proxy_takeover",
            "代理接管期间不能恢复配置文件，请先关闭代理接管。",
            "Config files cannot be reverted while the proxy has taken over this app; turn takeover off first.",
        ));
    }

    let paths: Vec<PathBuf> = entry.files.iter().map(|f| PathBuf::from(&f.path)).collect();
    let before = FilesState::capture(&paths);
    let previous = crate::settings::get_effective_current_provider(&state.db, &app)?;
    history.restore_files(id, target)?;
    let after = FilesState::capture(&paths);

    let target_provider = match target {
        RevertTarget::Before => entry.from_id.clone(),
        RevertTarget::After => entry.to_id.clone(),
    };
    if let Some(provider_id) = target_provider.as_deref() {
        let exists = state
            .db
            .get_provider_by_id(provider_id, app.as_str())?
            .is_some();
        if exists && !app.is_additive_mode() {
            crate::settings::set_current_provider(&app, Some(provider_id))?;
            state.db.set_current_provider(app.as_str(), provider_id)?;
        }
    }

    let recorded = history.record(
        app.as_str(),
        SwitchHistoryKind::Revert,
        (
            previous.clone(),
            provider_name(state, &app, previous.as_deref()),
        ),
        (
            target_provider.clone(),
            provider_name(state, &app, target_provider.as_deref()),
        ),
        &before,
        &after,
        retain_count(),
    )?;
    Ok(recorded.unwrap_or(entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn revert_restores_byte_identical_files_and_survives_reload() {
        let tmp = tempfile::tempdir().unwrap();
        let settings = tmp.path().join("live").join("settings.json");
        let auth = tmp.path().join("live").join("auth.json");
        let paths = vec![settings.clone(), auth.clone()];
        let history = SwitchHistory::at(tmp.path().join("history"));

        // a -> b: settings changes, auth is created.
        write(&settings, "{\n  \"env\": {\"A\": \"1\"}\n}\n");
        let s0 = FilesState::capture(&paths);
        write(&settings, "{\n  \"env\": {\"B\": \"2\"}\r\n}");
        write(&auth, "token-b\u{0}\u{7f}");
        let s1 = FilesState::capture(&paths);
        let first = history
            .record(
                "claude",
                SwitchHistoryKind::Switch,
                (Some("a".into()), Some("A".into())),
                (Some("b".into()), Some("B".into())),
                &s0,
                &s1,
                10,
            )
            .unwrap()
            .unwrap();
        // b -> c.
        write(&settings, "{\"env\": {\"C\": \"3\"}}");
        std::fs::remove_file(&auth).unwrap();
        let s2 = FilesState::capture(&paths);
        history
            .record(
                "claude",
                SwitchHistoryKind::Switch,
                (Some("b".into()), None),
                (Some("c".into()), None),
                &s1,
                &s2,
                10,
            )
            .unwrap()
            .unwrap();

        // A fresh store on the same directory (app restart) sees both.
        let reloaded = SwitchHistory::at(tmp.path().join("history"));
        assert_eq!(reloaded.list(Some("claude")).len(), 2);
        assert_eq!(reloaded.list(Some("codex")).len(), 0);

        reloaded
            .restore_files(&first.id, RevertTarget::After)
            .unwrap();
        assert_eq!(FilesState::capture(&paths).0, s1.0);
        reloaded
            .restore_files(&first.id, RevertTarget::Before)
            .unwrap();
        assert_eq!(FilesState::capture(&paths).0, s0.0);
        assert!(
            !auth.exists(),
            "a file created by the switch is removed again"
        );

        let diff = reloaded.diff(&first.id).unwrap();
        assert!(diff[0].diff.contains("+  \"env\": {\"B\": \"2\"}"));
    }

    #[test]
    fn retention_keeps_newest_entries_and_drops_unreferenced_blobs() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.toml");
        let paths = vec![file.clone()];
        let history = SwitchHistory::at(tmp.path().join("history"));
        let mut previous = FilesState::capture(&paths);
        for i in 0..6 {
            write(&file, &format!("model = \"{i}\"\n"));
            let next = FilesState::capture(&paths);
            history
                .record(
                    "codex",
                    SwitchHistoryKind::Switch,
                    (None, None),
                    (Some(format!("p{i}")), None),
                    &previous,
                    &next,
                    3,
                )
                .unwrap();
            previous = next;
        }
        let entries = history.list(None);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].to_id.as_deref(), Some("p5"));
        let blobs = std::fs::read_dir(tmp.path().join("history").join("blobs"))
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".blob")
            })
            .count();
        // Entries p3..p5 reference the contents "2".."5".
        assert_eq!(blobs, 4);
    }

    #[test]
    fn unchanged_files_are_not_recorded() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.json");
        write(&file, "{}");
        let paths = vec![file];
        let state = FilesState::capture(&paths);
        let history = SwitchHistory::at(tmp.path().join("history"));
        let recorded = history
            .record(
                "claude",
                SwitchHistoryKind::Switch,
                (None, None),
                (None, None),
                &state,
                &state,
                10,
            )
            .unwrap();
        assert!(recorded.is_none());
        assert!(history.list(None).is_empty());
    }
}

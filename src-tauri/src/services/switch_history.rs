//! Switch history timeline with diff and one-click revert (CCS-715).
//!
//! Every provider switch that changes an app's live files records an entry
//! (time, app, from → to, and per file the content before and after the
//! switch). Contents are stored once each, content-addressed, in an
//! encrypted [`BackupStore`] namespace (`~/.cc-switch/switch-history/blobs/`,
//! 0600, CCS-907: they hold whole config files, keys included);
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
/// `history.json.corrupt-<ts>`: an index that could not be parsed (CCS-1014).
const CORRUPT_SUFFIX: &str = ".corrupt-";

/// The stored index (see [`SwitchHistory::load`]).
#[derive(Default)]
struct LoadedIndex {
    raw: Vec<serde_json::Value>,
    /// The index did not parse and was set aside.
    recovered: bool,
}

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
    /// A kind written by a newer version (CCS-1014): listed, never reverted.
    #[serde(other)]
    Unknown,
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
        BackupStore::at("switch-history", self.dir.join("blobs")).encrypted()
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join(INDEX_FILE)
    }

    /// The index as stored, one JSON value per entry (CCS-1014). Entries are
    /// kept as raw values so fields and kinds of a newer version survive a
    /// rewrite. A missing index is empty; an unreadable one is an error
    /// (nothing may overwrite it); an index that does not parse is renamed to
    /// `history.json.corrupt-<ts>` and reported as `recovered`.
    fn load(&self) -> Result<LoadedIndex, AppError> {
        let path = self.index_path();
        let text = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LoadedIndex::default())
            }
            Err(err) => return Err(AppError::io(&path, err)),
        };
        match serde_json::from_slice::<Vec<serde_json::Value>>(&text) {
            Ok(raw) => Ok(LoadedIndex {
                raw,
                recovered: false,
            }),
            Err(parse_err) => {
                let ts = chrono::Local::now().format("%Y%m%d_%H%M%S%3f");
                let corrupt = path.with_file_name(format!("{INDEX_FILE}{CORRUPT_SUFFIX}{ts}"));
                std::fs::rename(&path, &corrupt).map_err(|e| AppError::io(&path, e))?;
                log::error!(
                    "Switch history index could not be parsed ({parse_err}); kept as {}",
                    corrupt.display()
                );
                Ok(LoadedIndex {
                    raw: Vec::new(),
                    recovered: true,
                })
            }
        }
    }

    /// Parsed entries, oldest first. Entries that do not parse are skipped
    /// here but stay in the index.
    fn entries(&self) -> Vec<SwitchHistoryEntry> {
        match self.load() {
            Ok(index) => index
                .raw
                .into_iter()
                .filter_map(|value| serde_json::from_value(value).ok())
                .collect(),
            Err(err) => {
                log::warn!("Failed to read the switch history: {err}");
                Vec::new()
            }
        }
    }

    fn save(&self, entries: &[serde_json::Value]) -> Result<(), AppError> {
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
        let mut entries = self.entries();
        entries.reverse();
        entries.retain(|e| app.is_none_or(|a| e.app == a));
        entries
    }

    pub fn get(&self, id: &str) -> Option<SwitchHistoryEntry> {
        self.entries().into_iter().find(|e| e.id == id)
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
        let LoadedIndex {
            raw: mut entries,
            recovered,
        } = self.load()?;
        entries
            .push(serde_json::to_value(&entry).map_err(|e| AppError::JsonSerialize { source: e })?);
        let retain = retain.clamp(1, MAX_RETAIN);
        if entries.len() > retain {
            let excess = entries.len() - retain;
            entries.drain(..excess);
        }
        self.save(&entries)?;
        // The entries of a corrupt index are unknown: keep every blob.
        if !recovered {
            self.collect_garbage(&entries);
        }
        Ok(Some(entry))
    }

    /// Deletes blobs no entry references any more. Blobs named in a
    /// preserved corrupt index are kept, so it can still be repaired by hand.
    fn collect_garbage(&self, entries: &[serde_json::Value]) {
        let mut referenced: BTreeSet<&str> = BTreeSet::new();
        for file in entries
            .iter()
            .filter_map(|e| e.get("files").and_then(serde_json::Value::as_array))
            .flatten()
        {
            for key in ["beforeId", "afterId"] {
                if let Some(id) = file.get(key).and_then(serde_json::Value::as_str) {
                    referenced.insert(id);
                }
            }
        }
        let corrupt_indexes: Vec<String> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{INDEX_FILE}{CORRUPT_SUFFIX}"))
            })
            .filter_map(|e| std::fs::read(e.path()).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect();
        let Ok(read) = std::fs::read_dir(self.dir.join("blobs")) else {
            return;
        };
        let store = self.blobs();
        for name in read
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
        {
            if name.ends_with(&format!(".{BLOB_EXT}"))
                && !referenced.contains(name.as_str())
                && !corrupt_indexes.iter().any(|text| text.contains(&name))
            {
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
    if entry.kind == SwitchHistoryKind::Unknown {
        return Err(AppError::localized(
            "switch_history.read_only",
            "该记录由更新版本的 CC Switch 写入，只能查看，不能恢复。",
            "This entry was written by a newer version of CC Switch; it can be viewed but not reverted.",
        ));
    }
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

    fn blob_names(dir: &Path) -> BTreeSet<String> {
        std::fs::read_dir(dir.join("blobs"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".blob"))
            .collect()
    }

    fn record_change(history: &SwitchHistory, file: &Path, content: &str, retain: usize) {
        let paths = vec![file.to_path_buf()];
        let before = FilesState::capture(&paths);
        write(file, content);
        let after = FilesState::capture(&paths);
        history
            .record(
                "claude",
                SwitchHistoryKind::Switch,
                (None, None),
                (Some(content.into()), None),
                &before,
                &after,
                retain,
            )
            .unwrap()
            .unwrap();
    }

    /// CCS-1014: a corrupt index is set aside, not replaced, and its blobs
    /// survive the next switches.
    #[test]
    fn corrupt_index_keeps_old_blobs_and_the_corrupt_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("history");
        let file = tmp.path().join("settings.json");
        let history = SwitchHistory::at(&dir);
        record_change(&history, &file, "one", 10);
        record_change(&history, &file, "two", 10);
        let old_blobs = blob_names(&dir);
        assert_eq!(old_blobs.len(), 2);

        let index = dir.join(INDEX_FILE);
        let corrupt_text = format!("{}\n<<garbage", std::fs::read_to_string(&index).unwrap());
        std::fs::write(&index, &corrupt_text).unwrap();

        record_change(&history, &file, "three", 10);
        // A later switch collects garbage again; the old blobs stay.
        record_change(&history, &file, "four", 1);
        let blobs = blob_names(&dir);
        for blob in &old_blobs {
            assert!(blobs.contains(blob), "{blob} was deleted");
        }
        let corrupt: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("history.json.corrupt-"))
            .collect();
        assert_eq!(corrupt.len(), 1);
        assert_eq!(
            std::fs::read_to_string(dir.join(&corrupt[0])).unwrap(),
            corrupt_text
        );
        assert_eq!(history.list(None).len(), 1, "retain 1 after recovery");
    }

    /// CCS-1014: an index with a kind from a newer version loads, and the
    /// unknown entry survives a rewrite unchanged.
    #[test]
    fn index_with_an_unknown_kind_loads_and_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("history");
        std::fs::create_dir_all(&dir).unwrap();
        let future = serde_json::json!({
            "id": "1-future",
            "app": "claude",
            "at": 1,
            "kind": "teleport",
            "fromId": null,
            "fromName": null,
            "toId": "p",
            "toName": "P",
            "files": [],
            "source": "somethingNew"
        });
        std::fs::write(
            dir.join(INDEX_FILE),
            serde_json::to_vec(&vec![future.clone()]).unwrap(),
        )
        .unwrap();
        let history = SwitchHistory::at(&dir);
        let entries = history.list(None);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, SwitchHistoryKind::Unknown);

        record_change(&history, &tmp.path().join("a.json"), "x", 10);
        assert_eq!(history.list(None).len(), 2);
        let stored: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(dir.join(INDEX_FILE)).unwrap()).unwrap();
        assert_eq!(stored[0], future, "unknown kind and fields are kept");
    }

    /// CCS-907: blobs are encrypted at rest; a planted key is nowhere in the
    /// history directory, and revert still restores the exact bytes.
    #[test]
    fn history_blobs_hold_no_plaintext_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("history");
        let file = tmp.path().join("settings.json");
        write(
            &file,
            "{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-planted-history-0001\"}}",
        );
        let history = SwitchHistory::at(&dir);
        let paths = vec![file.clone()];
        let before = FilesState::capture(&paths);
        write(
            &file,
            "{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-planted-history-0002\"}}",
        );
        let after = FilesState::capture(&paths);
        history
            .record(
                "claude",
                SwitchHistoryKind::Switch,
                (Some("a".into()), Some("A".into())),
                (Some("b".into()), Some("B".into())),
                &before,
                &after,
                10,
            )
            .unwrap()
            .unwrap();
        fn grep(dir: &Path, needle: &[u8]) -> bool {
            std::fs::read_dir(dir).unwrap().flatten().any(|e| {
                let path = e.path();
                if path.is_dir() {
                    grep(&path, needle)
                } else {
                    std::fs::read(&path)
                        .unwrap()
                        .windows(needle.len())
                        .any(|w| w == needle)
                }
            })
        }
        assert!(!grep(&dir, b"sk-planted-history-000"));
        let entry = &history.list(None)[0];
        history
            .restore_files(&entry.id, RevertTarget::Before)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-planted-history-0001\"}}"
        );
    }

    /// CCS-907: history written before encryption (plaintext blobs) keeps
    /// working: diff and revert read it, the next record encrypts it.
    #[test]
    fn plaintext_blobs_of_older_versions_still_revert() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("history");
        let file = tmp.path().join("config.toml");
        write(&file, "token = \"old-plain-secret-1\"\n");
        let paths = vec![file.clone()];
        let before = FilesState::capture(&paths);
        write(&file, "token = \"old-plain-secret-2\"\n");
        let after = FilesState::capture(&paths);
        // An older version: the same layout without encryption.
        let blobs = BackupStore::at("switch-history", dir.join("blobs"));
        let put = |bytes: &[u8]| {
            let hash = format!("{:x}", Sha256::digest(bytes));
            blobs
                .save_with_retain(&format!("{}.", &hash[..32]), BLOB_EXT, bytes, usize::MAX)
                .unwrap()
                .id
        };
        let entry = serde_json::json!([{
            "id": "1-legacy",
            "app": "codex",
            "at": 1,
            "kind": "switch",
            "fromId": null,
            "fromName": null,
            "toId": "p",
            "toName": null,
            "files": [{
                "path": file.to_string_lossy(),
                "beforeId": put(before.0[0].1.as_deref().unwrap()),
                "afterId": put(after.0[0].1.as_deref().unwrap()),
            }]
        }]);
        std::fs::write(dir.join(INDEX_FILE), entry.to_string()).unwrap();

        let history = SwitchHistory::at(&dir);
        assert!(history.diff("1-legacy").unwrap()[0]
            .diff
            .contains("old-plain-secret-2"));
        history
            .restore_files("1-legacy", RevertTarget::Before)
            .unwrap();
        assert_eq!(FilesState::capture(&paths).0, before.0);

        // The next record re-encrypts the old blobs in place.
        record_change(&history, &tmp.path().join("other.json"), "x", 10);
        for name in blob_names(&dir) {
            let bytes = std::fs::read(dir.join("blobs").join(&name)).unwrap();
            assert!(crate::backup_store::sealed::is_sealed(&bytes), "{name}");
        }
        history
            .restore_files("1-legacy", RevertTarget::After)
            .unwrap();
        assert_eq!(FilesState::capture(&paths).0, after.0);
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

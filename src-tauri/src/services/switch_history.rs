//! Switch history timeline with diff and one-click revert (CCS-715).
//!
//! Every writer of an app's live files records an entry (time, app,
//! from → to, the [`SwitchSource`] that caused it, an optional group of
//! entries made by one operation, and per file the content before and after
//! the change): provider switches from every entry point, hot switches and
//! failover (pointer-only entries, the live files belong to the proxy),
//! sync applies, imports and edits of the current provider (CCS-1016).
//! Contents are stored once each, content-addressed, in an encrypted
//! [`BackupStore`] namespace (`~/.cc-switch/switch-history/blobs/`, 0600,
//! CCS-907: they hold whole config files, keys included); the entries live
//! in `~/.cc-switch/switch-history/history.json`, so the timeline survives
//! restarts. Retention (number of entries kept) is the `switchHistoryRetain`
//! setting; blobs no entry references are deleted.
//!
//! Reverting goes through the switch pipeline (CCS-1015): the outgoing
//! provider is backfilled from the live files, the files are restored, the
//! app's MCP servers are re-projected, the revert is recorded (so it can be
//! undone too) and the post-switch hook runs. The guarantee the UI gives:
//! when the live files are still exactly as the entry left them, the
//! restored files are byte-identical to the recorded ones. When they changed
//! since (a later switch, an MCP toggle, a hand edit), the revert warns and
//! restores the provider of that point instead: its configuration is written
//! as a normal switch would, which keeps MCP servers enabled since then.
//! Reverting a group (CCS-1304) reverts every entry of one operation, newest
//! first, under the switch locks of all apps involved.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::backup_store::BackupStore;
use crate::error::AppError;
use crate::services::provider::{SwitchContext, SwitchOutcome};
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

/// What caused a recorded change (CCS-1016).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SwitchSource {
    /// The main window (provider list, command palette, deep link confirm).
    Manual,
    /// The tray menu or the mini switcher.
    Tray,
    /// The `cc-switch` command line.
    Cli,
    /// A per-project auto-switch binding (CCS-717).
    AutoSwitch,
    /// The proxy failed over to another provider.
    Failover,
    /// A profile was applied.
    Profile,
    /// A history entry was reverted.
    Revert,
    /// A sync download, restore or database import rewrote the live files.
    SyncApply,
    /// A team bundle or deep-link import.
    Import,
    /// The current provider (or its common config) was edited.
    Edit,
    /// A source written by a newer version.
    #[serde(other)]
    Unknown,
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
    /// Empty for a pointer-only entry (hot switch, failover).
    pub files: Vec<SwitchHistoryFile>,
    /// `None` for entries recorded before sources existed.
    #[serde(default)]
    pub source: Option<SwitchSource>,
    /// Entries written by one operation (a profile apply, an import, a group
    /// revert) share a group id and can be reverted together (CCS-1304).
    #[serde(default)]
    pub group_id: Option<String>,
}

/// Everything about a change except the file contents (see
/// [`SwitchHistory::record`]).
#[derive(Debug, Clone)]
pub struct RecordMeta {
    pub app: String,
    pub kind: SwitchHistoryKind,
    pub source: SwitchSource,
    pub group_id: Option<String>,
    /// (provider id, provider name) before the change.
    pub from: (Option<String>, Option<String>),
    /// (provider id, provider name) after the change.
    pub to: (Option<String>, Option<String>),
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SwitchRevertTarget"))]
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
    /// Returns `None` when no file changed and the provider pointer stayed
    /// the same; a pointer change without file changes is recorded as a
    /// pointer-only entry.
    pub fn record(
        &self,
        meta: &RecordMeta,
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
        if files.is_empty() && meta.from.0 == meta.to.0 {
            return Ok(None);
        }
        let now = chrono::Utc::now();
        let entry = SwitchHistoryEntry {
            id: format!(
                "{}-{}",
                now.timestamp_millis(),
                &uuid::Uuid::new_v4().simple().to_string()[..8]
            ),
            app: meta.app.clone(),
            at: now.timestamp_millis(),
            kind: meta.kind,
            from_id: meta.from.0.clone(),
            from_name: meta.from.1.clone(),
            to_id: meta.to.0.clone(),
            to_name: meta.to.1.clone(),
            files,
            source: Some(meta.source),
            group_id: meta.group_id.clone(),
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

/// Records a change of `app`'s live files and/or current provider (no-op
/// in a dry run). Failures are logged: the change itself already happened.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_change(
    state: &AppState,
    app: &AppType,
    kind: SwitchHistoryKind,
    ctx: &SwitchContext,
    from: Option<&str>,
    to: Option<&str>,
    before: &FilesState,
    after: &FilesState,
) -> Option<SwitchHistoryEntry> {
    if crate::dry_run::active() {
        return None;
    }
    let meta = RecordMeta {
        app: app.as_str().to_string(),
        kind,
        source: ctx.source,
        group_id: ctx.group_id.clone(),
        from: (from.map(str::to_string), provider_name(state, app, from)),
        to: (to.map(str::to_string), provider_name(state, app, to)),
    };
    match SwitchHistory::default_store().record(&meta, before, after, retain_count()) {
        Ok(entry) => entry,
        Err(err) => {
            log::warn!(
                "Failed to record the {} change in the history: {err}",
                app.as_str()
            );
            None
        }
    }
}

/// Live files of `app` the history tracks.
pub(crate) fn tracked_paths(app: &AppType) -> Vec<PathBuf> {
    crate::services::provider::adapters::adapter_for(app).live_paths()
}

/// Result of a revert (CCS-1015).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RevertResult {
    /// The entries the revert recorded (none when nothing changed).
    pub entries: Vec<SwitchHistoryEntry>,
    /// Every restored file is byte-identical to the recorded content: the
    /// live files were still as the reverted entries left them.
    pub byte_identical: bool,
    /// `filesChangedSince:<app>`: the live files changed after the entry, so
    /// the provider of that point was restored instead of the bytes. Also
    /// the warnings of the switches made.
    pub warnings: Vec<String>,
}

/// One reverted entry, before the post-switch hook ran.
struct RevertStep {
    outcome: SwitchOutcome,
    byte_identical: bool,
    warnings: Vec<String>,
}

fn read_only_error() -> AppError {
    AppError::localized(
        "switch_history.read_only",
        "该记录由更新版本的 CC Switch 写入，只能查看，不能恢复。",
        "This entry was written by a newer version of CC Switch; it can be viewed but not reverted.",
    )
}

impl SwitchHistory {
    /// Entries of one group, newest first.
    pub fn group(&self, group_id: &str) -> Vec<SwitchHistoryEntry> {
        let mut entries = self.list(None);
        entries.retain(|e| e.group_id.as_deref() == Some(group_id));
        entries
    }

    /// Whether the files of `entry` currently hold exactly their `side`
    /// contents. A missing blob counts as "changed".
    fn files_match(&self, entry: &SwitchHistoryEntry, side: RevertTarget) -> bool {
        entry.files.iter().all(|file| {
            let blob = match side {
                RevertTarget::Before => &file.before_id,
                RevertTarget::After => &file.after_id,
            };
            let expected = match blob.as_deref().map(|b| self.read_blob(b)).transpose() {
                Ok(expected) => expected,
                Err(_) => return false,
            };
            std::fs::read(&file.path).ok() == expected
        })
    }
}

/// Reverts entry `id` (CCS-715, CCS-1015) through the switch pipeline:
/// backfill → restore → MCP re-projection → record → post-switch hook.
pub fn revert(state: &AppState, id: &str, target: RevertTarget) -> Result<RevertResult, AppError> {
    let history = SwitchHistory::default_store();
    let entry = history.get(id).ok_or_else(|| not_found(id))?;
    if entry.kind == SwitchHistoryKind::Unknown {
        return Err(read_only_error());
    }
    let app: AppType = entry.app.parse()?;
    let step = {
        let _switch_guard = crate::services::provider::lock_switch_blocking(state, &app);
        revert_locked(state, &history, &entry, target, None)?
    };
    Ok(finish_revert(state, vec![step]))
}

/// Reverts every entry of group `group_id` (CCS-1304): newest first when
/// going back to `Before`, oldest first for `After`, under the switch locks
/// of every app involved. The revert entries form a new group.
pub fn revert_group(
    state: &AppState,
    group_id: &str,
    target: RevertTarget,
) -> Result<RevertResult, AppError> {
    let history = SwitchHistory::default_store();
    let mut entries = history.group(group_id);
    if entries.is_empty() {
        return Err(not_found(group_id));
    }
    if entries.iter().any(|e| e.kind == SwitchHistoryKind::Unknown) {
        return Err(read_only_error());
    }
    if target == RevertTarget::After {
        entries.reverse();
    }
    let mut apps = Vec::new();
    for entry in &entries {
        let app: AppType = entry.app.parse()?;
        if !apps.contains(&app) {
            apps.push(app);
        }
    }
    let new_group = crate::services::provider::post_switch::new_group_id();
    let mut steps = Vec::new();
    let failure = {
        let _guards = crate::services::provider::lock_switches_blocking(state, &apps);
        let mut failure = None;
        for entry in &entries {
            match revert_locked(state, &history, entry, target, Some(&new_group)) {
                Ok(step) => steps.push(step),
                Err(err) => {
                    failure = Some(err);
                    break;
                }
            }
        }
        failure
    };
    let result = finish_revert(state, steps);
    match failure {
        Some(err) => Err(err),
        None => Ok(result),
    }
}

/// Runs the post-switch hook of each step (locks released).
fn finish_revert(state: &AppState, steps: Vec<RevertStep>) -> RevertResult {
    let mut result = RevertResult {
        entries: Vec::new(),
        byte_identical: true,
        warnings: Vec::new(),
    };
    for step in steps {
        if step.outcome.entry.is_some() || step.outcome.pointer_changed() {
            crate::services::provider::post_switch::after_switch(state, &step.outcome);
        }
        result.byte_identical &= step.byte_identical;
        result.warnings.extend(step.warnings);
        result.entries.extend(step.outcome.entry);
    }
    result
}

/// Reverts one entry; the caller holds the app's switch lock.
fn revert_locked(
    state: &AppState,
    history: &SwitchHistory,
    entry: &SwitchHistoryEntry,
    target: RevertTarget,
    group_id: Option<&str>,
) -> Result<RevertStep, AppError> {
    use crate::services::provider::ProviderService;

    let app: AppType = entry.app.parse()?;
    let ctx = SwitchContext {
        source: SwitchSource::Revert,
        group_id: group_id.map(str::to_string),
    };
    let target_provider = match target {
        RevertTarget::Before => entry.from_id.clone(),
        RevertTarget::After => entry.to_id.clone(),
    }
    .filter(|id| {
        state
            .db
            .get_provider_by_id(id, app.as_str())
            .ok()
            .flatten()
            .is_some()
    });
    let taken_over = crate::services::provider::has_live_backup(state, &app)
        || state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app);
    let unchanged = !entry.files.is_empty() && history.files_match(entry, RevertTarget::After);

    let mut warnings = Vec::new();
    if unchanged && !taken_over {
        return restore_bytes(
            state,
            history,
            entry,
            target,
            target_provider,
            &ctx,
            warnings,
        );
    }
    if !entry.files.is_empty() {
        warnings.push(format!("filesChangedSince:{}", app.as_str()));
    }
    let Some(provider_id) = target_provider else {
        // No provider to restore at that point (e.g. the first switch of an
        // app): only the recorded bytes can bring it back.
        if taken_over || entry.files.is_empty() {
            return Err(AppError::localized(
                "switch_history.nothing_to_restore",
                "该记录没有可恢复的供应商，代理接管期间也不能恢复配置文件。",
                "This entry has no provider to restore, and config files cannot be restored while the proxy has taken over this app.",
            ));
        }
        return restore_bytes(state, history, entry, target, None, &ctx, warnings);
    };
    // Provider-level restore: a normal switch to the provider of that point
    // (backfill, live write, MCP re-projection, record).
    let current = crate::settings::get_effective_current_provider(&state.db, &app)?;
    if current.as_deref() == Some(provider_id.as_str()) && !taken_over {
        let providers = state.db.get_all_providers(app.as_str())?;
        let mut backfill = crate::services::provider::SwitchResult::default();
        ProviderService::backfill_outgoing(state, &app, &providers, &provider_id, &mut backfill);
        warnings.extend(backfill.warnings);
    }
    let outcome = ProviderService::switch_locked(state, app, &provider_id, &ctx)?;
    warnings.extend(outcome.warnings.iter().cloned());
    Ok(RevertStep {
        outcome,
        byte_identical: false,
        warnings,
    })
}

/// The byte-level restore: the live files are written back exactly as
/// recorded, the outgoing provider is backfilled first and MCP servers are
/// re-projected after.
fn restore_bytes(
    state: &AppState,
    history: &SwitchHistory,
    entry: &SwitchHistoryEntry,
    target: RevertTarget,
    target_provider: Option<String>,
    ctx: &SwitchContext,
    mut warnings: Vec<String>,
) -> Result<RevertStep, AppError> {
    let app: AppType = entry.app.parse()?;
    let mut paths = tracked_paths(&app);
    for file in &entry.files {
        let path = PathBuf::from(&file.path);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let before = FilesState::capture(&paths);
    let previous = crate::settings::get_effective_current_provider(&state.db, &app)?;

    // Live edits since the switch belong to the outgoing provider.
    if let (Some(current), Some(target_id)) = (previous.as_deref(), target_provider.as_deref()) {
        if current != target_id {
            let providers = state.db.get_all_providers(app.as_str())?;
            let mut backfill = crate::services::provider::SwitchResult::default();
            crate::services::provider::ProviderService::backfill_outgoing(
                state,
                &app,
                &providers,
                current,
                &mut backfill,
            );
            warnings.extend(backfill.warnings);
        }
    }

    history.restore_files(&entry.id, target)?;

    if let Some(provider_id) = target_provider.as_deref() {
        if !app.is_additive_mode() {
            crate::settings::set_current_provider(&app, Some(provider_id))?;
            state.db.set_current_provider(app.as_str(), provider_id)?;
        }
    }
    // The restored file may carry an old MCP table (Codex `[mcp_servers]`
    // lives in config.toml): project the current MCP state again.
    if let Err(err) = crate::services::McpService::sync_enabled_for_app(state, &app) {
        log::warn!("MCP re-projection after a revert failed: {err}");
        warnings.push(format!("mcp_sync_failed:{}", app.as_str()));
    }
    let byte_identical = history.files_match(entry, target);

    let after = FilesState::capture(&paths);
    let to = target_provider.or_else(|| previous.clone());
    let recorded = record_change(
        state,
        &app,
        SwitchHistoryKind::Revert,
        ctx,
        previous.as_deref(),
        to.as_deref(),
        &before,
        &after,
    );
    Ok(RevertStep {
        outcome: SwitchOutcome {
            app,
            from_id: previous,
            to_id: to,
            source: SwitchSource::Revert,
            hot: false,
            warnings: Vec::new(),
            entry: recorded,
        },
        byte_identical,
        warnings,
    })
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
                &RecordMeta {
                    app: "claude".into(),
                    kind: SwitchHistoryKind::Switch,
                    source: SwitchSource::Manual,
                    group_id: None,
                    from: (Some("a".into()), Some("A".into())),
                    to: (Some("b".into()), Some("B".into())),
                },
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
                &RecordMeta {
                    app: "claude".into(),
                    kind: SwitchHistoryKind::Switch,
                    source: SwitchSource::Manual,
                    group_id: None,
                    from: (Some("b".into()), None),
                    to: (Some("c".into()), None),
                },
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
                    &RecordMeta {
                        app: "codex".into(),
                        kind: SwitchHistoryKind::Switch,
                        source: SwitchSource::Manual,
                        group_id: None,
                        from: (None, None),
                        to: (Some(format!("p{i}")), None),
                    },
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
                &RecordMeta {
                    app: "claude".into(),
                    kind: SwitchHistoryKind::Switch,
                    source: SwitchSource::Manual,
                    group_id: None,
                    from: (None, None),
                    to: (Some(content.into()), None),
                },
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
                &crate::services::switch_history::RecordMeta {
                    app: "claude".into(),
                    kind: SwitchHistoryKind::Switch,
                    source: crate::services::switch_history::SwitchSource::Manual,
                    group_id: None,
                    from: (Some("a".into()), Some("A".into())),
                    to: (Some("b".into()), Some("B".into())),
                },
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
                &RecordMeta {
                    app: "claude".into(),
                    kind: SwitchHistoryKind::Switch,
                    source: SwitchSource::Manual,
                    group_id: None,
                    from: (None, None),
                    to: (None, None),
                },
                &state,
                &state,
                10,
            )
            .unwrap();
        assert!(recorded.is_none());
        assert!(history.list(None).is_empty());
    }
}

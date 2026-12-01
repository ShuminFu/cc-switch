//! Session cleanup by app, age, size and project (AG-12).
//!
//! [`plan`] is the dry run: it lists every session that matches the filter
//! with the exact files that would be moved, and their total size. Pinned
//! sessions (AG-11) are never candidates. [`execute`] re-scans, checks that
//! each requested session still matches a listed, unpinned session, and moves
//! the same files into the trash (FEAT-16) instead of deleting them, so
//! *Restore* in the trash puts them back where they were.
//!
//! Only sessions stored as files are supported (Claude Code, Codex, Gemini
//! CLI, Grok Build); sessions read from SQLite stores are skipped and counted.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{ensure_within_provider_roots, SessionMeta};
use crate::database::dao::session_annotations::SessionAnnotation;
use crate::error::AppError;
use crate::services::trash::{self, TrashEntry, TrashKind};

/// Providers whose sessions can be moved to the trash.
pub const SUPPORTED_PROVIDERS: &[&str] = &["claude", "codex", "gemini", "grokbuild"];

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupFilter {
    /// Provider ids (`claude`, `codex`, ...); empty = every supported one.
    #[serde(default)]
    pub providers: Vec<String>,
    /// Only sessions whose last activity is at least this many days old.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub older_than_days: Option<u32>,
    /// Only sessions using at least this many bytes on disk.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub min_size_bytes: Option<u64>,
    /// Case-insensitive substring of the session's project directory.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub project: Option<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupCandidate {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    #[cfg_attr(test, ts(optional))]
    pub title: Option<String>,
    #[cfg_attr(test, ts(optional))]
    pub project_dir: Option<String>,
    /// Unix milliseconds.
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub last_active_at: Option<i64>,
    #[cfg_attr(test, ts(type = "number"))]
    pub size_bytes: u64,
    /// Absolute paths that would be moved (files or directories).
    pub files: Vec<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPlan {
    pub candidates: Vec<CleanupCandidate>,
    #[cfg_attr(test, ts(type = "number"))]
    pub total_bytes: u64,
    /// Matching sessions skipped because they are pinned.
    pub skipped_pinned: u32,
    /// Matching sessions skipped because they are not stored as files.
    pub skipped_unsupported: u32,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupTarget {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    /// Trash entry ids, one per moved session.
    pub trash_ids: Vec<String>,
    #[cfg_attr(test, ts(type = "number"))]
    pub moved_bytes: u64,
    /// `(source path, reason)` of sessions that were not moved.
    pub failed: Vec<(String, String)>,
}

/// Trash payload of a moved session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionSnapshot {
    provider_id: String,
    session_id: String,
    source_path: String,
    size_bytes: u64,
    files: Vec<TrashedPath>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrashedPath {
    original: String,
    /// Name inside the entry's `.files` directory.
    stored: String,
}

fn key(provider: &str, session: &str) -> (String, String) {
    (provider.to_string(), session.to_string())
}

/// Pinned `(provider, session id)` pairs.
pub fn pinned_set(annotations: &[SessionAnnotation]) -> HashSet<(String, String)> {
    annotations
        .iter()
        .filter(|a| a.pinned)
        .map(|a| key(&a.provider_id, &a.session_id))
        .collect()
}

fn path_size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .map(|rd| rd.flatten().map(|e| path_size(&e.path())).sum())
            .unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// The paths that make up a file session, validated to be inside the
/// provider's session roots. `None` for unsupported providers.
pub(crate) fn session_paths(provider_id: &str, source_path: &str) -> Result<Vec<PathBuf>, String> {
    let source = ensure_within_provider_roots(provider_id, Path::new(source_path))?;
    let paths = match provider_id {
        "claude" => {
            // The transcript plus its sidecar folder (sub-agent logs, tool results).
            let mut v = vec![source.clone()];
            if let (Some(parent), Some(stem)) = (source.parent(), source.file_stem()) {
                let sidecar = parent.join(stem);
                if sidecar.is_dir() {
                    v.push(sidecar);
                }
            }
            v
        }
        "codex" | "gemini" => vec![source],
        "grokbuild" => {
            // `<root>/<session id>/summary.json`: the whole session folder.
            let dir = source
                .parent()
                .ok_or_else(|| format!("invalid session path {source_path}"))?;
            ensure_within_provider_roots(provider_id, dir)?;
            vec![dir.to_path_buf()]
        }
        other => return Err(format!("sessions of {other} cannot be moved to the trash")),
    };
    Ok(paths)
}

fn activity_ms(s: &SessionMeta) -> Option<i64> {
    s.last_active_at.or(s.created_at)
}

/// Dry run: the sessions matching `filter`, largest first.
pub fn plan(
    sessions: &[SessionMeta],
    annotations: &[SessionAnnotation],
    filter: &CleanupFilter,
    now_ms: i64,
) -> CleanupPlan {
    let pinned = pinned_set(annotations);
    let project = filter
        .project
        .as_deref()
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty());
    let mut out = CleanupPlan::default();
    for s in sessions {
        if !filter.providers.is_empty() && !filter.providers.contains(&s.provider_id) {
            continue;
        }
        if let Some(days) = filter.older_than_days {
            let cutoff = now_ms - i64::from(days) * 86_400_000;
            match activity_ms(s) {
                Some(ts) if ts <= cutoff => {}
                _ => continue,
            }
        }
        if let Some(p) = &project {
            let dir = s.project_dir.as_deref().unwrap_or_default().to_lowercase();
            if !dir.contains(p.as_str()) {
                continue;
            }
        }
        let Some(source) = s.source_path.as_deref() else {
            continue;
        };
        if !SUPPORTED_PROVIDERS.contains(&s.provider_id.as_str()) || source.starts_with("sqlite:") {
            out.skipped_unsupported += 1;
            continue;
        }
        let Ok(paths) = session_paths(&s.provider_id, source) else {
            continue;
        };
        let size: u64 = paths.iter().map(|p| path_size(p)).sum();
        if filter.min_size_bytes.is_some_and(|min| size < min) {
            continue;
        }
        if pinned.contains(&key(&s.provider_id, &s.session_id)) {
            out.skipped_pinned += 1;
            continue;
        }
        out.total_bytes += size;
        out.candidates.push(CleanupCandidate {
            provider_id: s.provider_id.clone(),
            session_id: s.session_id.clone(),
            source_path: source.to_string(),
            title: s.title.clone(),
            project_dir: s.project_dir.clone(),
            last_active_at: activity_ms(s),
            size_bytes: size,
            files: paths.iter().map(|p| p.display().to_string()).collect(),
        });
    }
    out.candidates.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then(a.source_path.cmp(&b.source_path))
    });
    out
}

/// Rename, or copy + remove when the trash is on another file system.
fn move_path(src: &Path, dest: &Path) -> Result<(), AppError> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    if std::fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    if src.is_dir() {
        copy_dir(src, dest)?;
        std::fs::remove_dir_all(src).map_err(|e| AppError::io(src, e))
    } else {
        std::fs::copy(src, dest).map_err(|e| AppError::io(dest, e))?;
        std::fs::remove_file(src).map_err(|e| AppError::io(src, e))
    }
}

fn copy_dir(src: &Path, dest: &Path) -> Result<(), AppError> {
    std::fs::create_dir_all(dest).map_err(|e| AppError::io(dest, e))?;
    for entry in std::fs::read_dir(src).map_err(|e| AppError::io(src, e))? {
        let entry = entry.map_err(|e| AppError::io(src, e))?;
        let path = entry.path();
        let target = dest.join(entry.file_name());
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            copy_dir(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| AppError::io(&target, e))?;
        }
    }
    Ok(())
}

/// Move one session's files into a new trash entry in `dir`.
fn trash_session(
    dir: &Path,
    meta: &SessionMeta,
    source: &str,
    paths: &[PathBuf],
) -> Result<(String, u64), AppError> {
    let size: u64 = paths.iter().map(|p| path_size(p)).sum();
    let files: Vec<TrashedPath> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| TrashedPath {
            original: p.display().to_string(),
            stored: format!(
                "{i}-{}",
                p.file_name().and_then(|n| n.to_str()).unwrap_or("item")
            ),
        })
        .collect();
    let snapshot = SessionSnapshot {
        provider_id: meta.provider_id.clone(),
        session_id: meta.session_id.clone(),
        source_path: source.to_string(),
        size_bytes: size,
        files: files.clone(),
    };
    let payload =
        serde_json::to_value(&snapshot).map_err(|e| AppError::JsonSerialize { source: e })?;
    let name = meta
        .title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| meta.session_id.clone());
    let entry = trash::put_in(
        dir,
        TrashKind::Session,
        Some(&meta.provider_id),
        &meta.session_id,
        &name,
        payload,
    )?;
    let store = trash::files_dir(dir, &entry.id)?;
    let mut moved: Vec<(&TrashedPath, PathBuf)> = Vec::new();
    for (file, path) in files.iter().zip(paths) {
        let dest = store.join(&file.stored);
        if let Err(e) = move_path(path, &dest) {
            // Put back what was already moved; the session stays whole.
            for (done, from) in moved {
                let _ = move_path(&from, Path::new(&done.original));
            }
            let _ = trash::remove_in(dir, &entry.id);
            return Err(e);
        }
        moved.push((file, dest));
    }
    Ok((entry.id, size))
}

/// Move the requested sessions to the trash in `dir`. Each must still be a
/// listed (`sessions`), unpinned, file-based session.
pub fn execute_in(
    dir: &Path,
    sessions: &[SessionMeta],
    annotations: &[SessionAnnotation],
    targets: &[CleanupTarget],
) -> CleanupResult {
    let pinned = pinned_set(annotations);
    let listed: HashMap<(String, String, String), &SessionMeta> = sessions
        .iter()
        .filter_map(|s| {
            s.source_path
                .as_ref()
                .map(|p| ((s.provider_id.clone(), s.session_id.clone(), p.clone()), s))
        })
        .collect();
    let mut out = CleanupResult::default();
    for t in targets {
        let fail = |out: &mut CleanupResult, why: String| {
            out.failed.push((t.source_path.clone(), why));
        };
        let Some(meta) = listed.get(&(
            t.provider_id.clone(),
            t.session_id.clone(),
            t.source_path.clone(),
        )) else {
            fail(&mut out, "session not found".into());
            continue;
        };
        if pinned.contains(&key(&t.provider_id, &t.session_id)) {
            fail(&mut out, "session is pinned".into());
            continue;
        }
        let paths = match session_paths(&t.provider_id, &t.source_path) {
            Ok(p) => p,
            Err(e) => {
                fail(&mut out, e);
                continue;
            }
        };
        match trash_session(dir, meta, &t.source_path, &paths) {
            Ok((id, size)) => {
                super::search::remove_session(&t.provider_id, &t.source_path);
                out.trash_ids.push(id);
                out.moved_bytes += size;
            }
            Err(e) => fail(&mut out, e.to_string()),
        }
    }
    out
}

pub fn execute(annotations: &[SessionAnnotation], targets: &[CleanupTarget]) -> CleanupResult {
    let sessions = super::scan_sessions();
    execute_in(&trash::trash_dir(), &sessions, annotations, targets)
}

/// Restore a trashed session: move its files back. Refuses when any original
/// path exists again (nothing is overwritten).
pub fn restore_entry(dir: &Path, entry: &TrashEntry) -> Result<(), AppError> {
    let snap: SessionSnapshot = serde_json::from_value(entry.payload.clone())
        .map_err(|e| AppError::Message(format!("corrupt session snapshot: {e}")))?;
    let store = trash::files_dir(dir, &entry.id)?;
    for f in &snap.files {
        if Path::new(&f.original).exists() {
            return Err(AppError::InvalidInput(format!(
                "restore target already exists: {}",
                f.original
            )));
        }
        if !store.join(&f.stored).exists() {
            return Err(AppError::Message(format!(
                "files of session {} are missing from the trash",
                snap.session_id
            )));
        }
    }
    for f in &snap.files {
        move_path(&store.join(&f.stored), Path::new(&f.original))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "cleanup_tests.rs"]
mod tests;

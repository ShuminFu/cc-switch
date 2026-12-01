//! Trash for destructive actions (FEAT-16, UX-15).
//!
//! Deleted providers, MCP servers, prompts, skills (with their files),
//! profiles and universal providers are snapshotted as JSON files under
//! `<app config dir>/trash/` so they can be restored from the UI. A skill's
//! files are copied to `<entry id>.files/` next to its JSON. Entries are
//! purged after [`TRASH_RETENTION_DAYS`]. Snapshots may contain API keys, so
//! they are written with `atomic_write` (0600 for new files on Unix).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::{AppType, InstalledSkill, McpServer};
use crate::database::Profile;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::provider::{Provider, UniversalProvider};
use crate::services::{McpService, ProviderService};
use crate::store::AppState;

/// How long trashed items are kept before being purged.
pub const TRASH_RETENTION_DAYS: i64 = 30;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrashKind {
    Provider,
    Mcp,
    Prompt,
    Skill,
    Profile,
    UniversalProvider,
    /// AG-12: a session's files, moved here by the cleanup.
    Session,
}

/// A trashed item. `payload` is the full serialized object.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub id: String,
    pub kind: TrashKind,
    /// App id for providers and prompts (provider id for sessions); `None`
    /// for the other kinds.
    pub app: Option<String>,
    pub item_id: String,
    pub name: String,
    /// Unix seconds.
    pub deleted_at: i64,
    pub payload: Value,
}

/// Summary sent to the UI (no payload, which may hold secrets).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    pub id: String,
    pub kind: TrashKind,
    pub app: Option<String>,
    pub item_id: String,
    pub name: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub deleted_at: i64,
    #[cfg_attr(test, ts(type = "number"))]
    pub expires_at: i64,
}

impl From<&TrashEntry> for TrashItem {
    fn from(e: &TrashEntry) -> Self {
        Self {
            id: e.id.clone(),
            kind: e.kind,
            app: e.app.clone(),
            item_id: e.item_id.clone(),
            name: e.name.clone(),
            deleted_at: e.deleted_at,
            expires_at: e.deleted_at + TRASH_RETENTION_DAYS * 86_400,
        }
    }
}

pub fn trash_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("trash")
}

fn is_valid_entry_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn entry_path(dir: &Path, id: &str) -> Result<PathBuf, AppError> {
    if !is_valid_entry_id(id) {
        return Err(AppError::InvalidInput(format!("invalid trash id: {id}")));
    }
    Ok(dir.join(format!("{id}.json")))
}

/// Directory holding the files of a trashed skill or session.
pub(crate) fn files_dir(dir: &Path, id: &str) -> Result<PathBuf, AppError> {
    if !is_valid_entry_id(id) {
        return Err(AppError::InvalidInput(format!("invalid trash id: {id}")));
    }
    Ok(dir.join(format!("{id}.files")))
}

fn remove_files_dir(dir: &Path, id: &str) {
    if let Ok(path) = files_dir(dir, id) {
        if path.is_dir() {
            if let Err(e) = std::fs::remove_dir_all(&path) {
                log::warn!("trash: cannot remove {}: {e}", path.display());
            }
        }
    }
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Store a snapshot in `dir` and return the new entry.
pub fn put_in(
    dir: &Path,
    kind: TrashKind,
    app: Option<&str>,
    item_id: &str,
    name: &str,
    payload: Value,
) -> Result<TrashEntry, AppError> {
    let entry = TrashEntry {
        id: uuid::Uuid::new_v4().simple().to_string(),
        kind,
        app: app.map(str::to_string),
        item_id: item_id.to_string(),
        name: name.to_string(),
        deleted_at: now_secs(),
        payload,
    };
    let bytes = serde_json::to_vec_pretty(&entry)
        .map_err(|e| AppError::Message(format!("serialize trash entry: {e}")))?;
    crate::config::atomic_write(&entry_path(dir, &entry.id)?, &bytes)?;
    Ok(entry)
}

/// All readable entries in `dir`, newest first. Unreadable files are skipped.
pub fn list_in(dir: &Path) -> Vec<TrashEntry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<TrashEntry> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.deleted_at));
    entries
}

pub fn get_in(dir: &Path, id: &str) -> Result<TrashEntry, AppError> {
    let path = entry_path(dir, id)?;
    let bytes = std::fs::read(&path).map_err(|e| AppError::io(&path, e))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| AppError::Message(format!("corrupt trash entry {id}: {e}")))
}

pub fn remove_in(dir: &Path, id: &str) -> Result<(), AppError> {
    let path = entry_path(dir, id)?;
    remove_files_dir(dir, id);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AppError::io(&path, e)),
    }
}

/// Delete entries older than the retention period (and unreadable files).
/// Returns how many files were removed.
pub fn purge_expired_in(dir: &Path, now: i64) -> usize {
    let Ok(read) = std::fs::read_dir(dir) else {
        return 0;
    };
    let cutoff = now - TRASH_RETENTION_DAYS * 86_400;
    let mut removed = 0;
    let mut file_dirs = Vec::new();
    for e in read.flatten() {
        let path = e.path();
        if path.is_dir() {
            file_dirs.push(path);
            continue;
        }
        if path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let expired = match std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<TrashEntry>(&b).ok())
        {
            Some(entry) => entry.deleted_at < cutoff,
            None => true,
        };
        if expired && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    // Skill file directories whose JSON entry is gone (expired or removed).
    for path in file_dirs {
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".files"))
        else {
            continue;
        };
        if !dir.join(format!("{id}.json")).exists() {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
    removed
}

// ---- app-level helpers -----------------------------------------------------

/// Snapshot a provider before deletion and return the trash entry id.
/// Failures are logged, never fatal.
pub fn trash_provider(app: &AppType, provider: &Provider) -> Option<String> {
    let payload = match serde_json::to_value(provider) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("trash: cannot serialize provider: {e}");
            return None;
        }
    };
    match put_in(
        &trash_dir(),
        TrashKind::Provider,
        Some(app.as_str()),
        &provider.id,
        &provider.name,
        payload,
    ) {
        Ok(entry) => Some(entry.id),
        Err(e) => {
            log::warn!("trash: cannot store provider snapshot: {e}");
            None
        }
    }
}

/// Snapshot an MCP server before deletion. Failures are logged, never fatal.
pub fn trash_mcp_server(server: &McpServer) {
    let payload = match serde_json::to_value(server) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("trash: cannot serialize MCP server: {e}");
            return;
        }
    };
    if let Err(e) = put_in(
        &trash_dir(),
        TrashKind::Mcp,
        None,
        &server.id,
        &server.name,
        payload,
    ) {
        log::warn!("trash: cannot store MCP snapshot: {e}");
    }
}

fn store_snapshot(
    kind: TrashKind,
    app: Option<&str>,
    item_id: &str,
    name: &str,
    payload: Result<Value, serde_json::Error>,
) -> Option<TrashEntry> {
    let payload = match payload {
        Ok(v) => v,
        Err(e) => {
            log::warn!("trash: cannot serialize {kind:?}: {e}");
            return None;
        }
    };
    match put_in(&trash_dir(), kind, app, item_id, name, payload) {
        Ok(entry) => Some(entry),
        Err(e) => {
            log::warn!("trash: cannot store {kind:?} snapshot: {e}");
            None
        }
    }
}

/// Snapshot a prompt before deletion (UX-15). Failures are logged.
pub fn trash_prompt(app: &AppType, prompt: &Prompt) -> Option<String> {
    store_snapshot(
        TrashKind::Prompt,
        Some(app.as_str()),
        &prompt.id,
        &prompt.name,
        serde_json::to_value(prompt),
    )
    .map(|e| e.id)
}

/// Snapshot an installed skill and copy its files (`source`, usually the SSOT
/// directory) into the trash before uninstalling. Failures are logged.
pub fn trash_skill(skill: &InstalledSkill, source: Option<&Path>) -> Option<String> {
    trash_skill_in(&trash_dir(), skill, source)
}

pub(crate) fn trash_skill_in(
    dir: &Path,
    skill: &InstalledSkill,
    source: Option<&Path>,
) -> Option<String> {
    let payload = match serde_json::to_value(skill) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("trash: cannot serialize skill: {e}");
            return None;
        }
    };
    let entry = match put_in(dir, TrashKind::Skill, None, &skill.id, &skill.name, payload) {
        Ok(e) => e,
        Err(e) => {
            log::warn!("trash: cannot store skill snapshot: {e}");
            return None;
        }
    };
    if let Some(source) = source.filter(|p| p.is_dir()) {
        let copied = files_dir(dir, &entry.id).and_then(|dest| {
            crate::services::skill::SkillService::copy_dir_recursive(source, &dest)
                .map_err(|e| AppError::Message(e.to_string()))
        });
        if let Err(e) = copied {
            // Without its files the entry could not restore fully.
            log::warn!("trash: cannot copy skill files: {e}");
            let _ = remove_in(dir, &entry.id);
            return None;
        }
    }
    Some(entry.id)
}

/// Serializable copy of a profile row plus the scopes it was current for.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileSnapshot {
    id: String,
    name: String,
    payload: String,
    sort_order: Option<i64>,
    created_at: Option<i64>,
    updated_at: Option<i64>,
    #[serde(default)]
    current_scopes: Vec<String>,
}

/// Snapshot a profile (and the scopes it is current for) before deletion.
pub fn trash_profile(profile: &Profile, current_scopes: Vec<String>) -> Option<String> {
    let snap = ProfileSnapshot {
        id: profile.id.clone(),
        name: profile.name.clone(),
        payload: profile.payload.clone(),
        sort_order: profile.sort_order,
        created_at: profile.created_at,
        updated_at: profile.updated_at,
        current_scopes,
    };
    store_snapshot(
        TrashKind::Profile,
        None,
        &profile.id,
        &profile.name,
        serde_json::to_value(&snap),
    )
    .map(|e| e.id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UniversalChild {
    app: String,
    provider: Provider,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UniversalSnapshot {
    provider: UniversalProvider,
    #[serde(default)]
    children: Vec<UniversalChild>,
}

/// Snapshot a universal provider and the per-app providers generated from it.
pub fn trash_universal_provider(
    provider: &UniversalProvider,
    children: Vec<(String, Provider)>,
) -> Option<String> {
    let snap = UniversalSnapshot {
        provider: provider.clone(),
        children: children
            .into_iter()
            .map(|(app, provider)| UniversalChild { app, provider })
            .collect(),
    };
    store_snapshot(
        TrashKind::UniversalProvider,
        None,
        &provider.id,
        &provider.name,
        serde_json::to_value(&snap),
    )
    .map(|e| e.id)
}

fn corrupt(kind: &str, e: serde_json::Error) -> AppError {
    AppError::Message(format!("corrupt {kind} snapshot: {e}"))
}

fn restore_prompt(state: &AppState, entry: &TrashEntry) -> Result<(), AppError> {
    let app = entry
        .app
        .as_deref()
        .ok_or_else(|| AppError::InvalidInput("trash entry has no app".into()))?;
    let app_type: AppType = app.parse()?;
    let prompt: Prompt =
        serde_json::from_value(entry.payload.clone()).map_err(|e| corrupt("prompt", e))?;
    if state
        .db
        .get_prompts(app_type.as_str())?
        .contains_key(&prompt.id)
    {
        return Err(AppError::InvalidInput(format!(
            "prompt {} already exists",
            prompt.id
        )));
    }
    // Through the service so an enabled prompt is written to the live file.
    let id = prompt.id.clone();
    crate::services::PromptService::upsert_prompt(state, app_type, &id, prompt)
}

fn restore_skill(state: &AppState, dir: &Path, entry: &TrashEntry) -> Result<(), AppError> {
    use crate::services::skill::SkillService;
    let skill: InstalledSkill =
        serde_json::from_value(entry.payload.clone()).map_err(|e| corrupt("skill", e))?;
    let existing = state.db.get_all_installed_skills()?;
    if existing.contains_key(&skill.id)
        || existing
            .values()
            .any(|s| s.directory.eq_ignore_ascii_case(&skill.directory))
    {
        return Err(AppError::InvalidInput(format!(
            "skill {} already exists",
            skill.directory
        )));
    }
    let files = files_dir(dir, &entry.id)?;
    if !files.is_dir() {
        return Err(AppError::Message(format!(
            "files of skill {} are missing from the trash",
            skill.directory
        )));
    }
    let ssot = SkillService::get_ssot_dir().map_err(|e| AppError::Message(e.to_string()))?;
    let target = ssot.join(&skill.directory);
    if target.exists() {
        return Err(AppError::InvalidInput(format!(
            "restore target already exists: {}",
            target.display()
        )));
    }
    SkillService::copy_dir_recursive(&files, &target)
        .map_err(|e| AppError::Message(e.to_string()))?;
    if let Err(e) = state.db.save_skill(&skill) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    for app in skill.apps.enabled_apps() {
        if let Err(e) = SkillService::sync_to_app_dir(&skill.directory, &app) {
            log::warn!("trash: cannot sync restored skill to {app:?}: {e}");
        }
    }
    Ok(())
}

fn restore_profile(state: &AppState, entry: &TrashEntry) -> Result<(), AppError> {
    let snap: ProfileSnapshot =
        serde_json::from_value(entry.payload.clone()).map_err(|e| corrupt("profile", e))?;
    if state.db.get_profile(&snap.id)?.is_some() {
        return Err(AppError::InvalidInput(format!(
            "profile {} already exists",
            snap.id
        )));
    }
    state.db.save_profile(&Profile {
        id: snap.id.clone(),
        name: snap.name,
        payload: snap.payload,
        sort_order: snap.sort_order,
        created_at: snap.created_at,
        updated_at: snap.updated_at,
    })?;
    // Mark it current again only where no other profile took its place.
    for scope in &snap.current_scopes {
        if state.db.get_current_profile_id(scope)?.is_none() {
            state.db.set_current_profile_id(scope, Some(&snap.id))?;
        }
    }
    Ok(())
}

fn restore_universal(state: &AppState, entry: &TrashEntry) -> Result<(), AppError> {
    let snap: UniversalSnapshot = serde_json::from_value(entry.payload.clone())
        .map_err(|e| corrupt("universal provider", e))?;
    if state
        .db
        .get_universal_provider(&snap.provider.id)?
        .is_some()
    {
        return Err(AppError::InvalidInput(format!(
            "universal provider {} already exists",
            snap.provider.id
        )));
    }
    state.db.save_universal_provider(&snap.provider)?;
    for child in &snap.children {
        if state
            .db
            .get_provider_by_id(&child.provider.id, &child.app)?
            .is_none()
        {
            state.db.save_provider(&child.app, &child.provider)?;
        }
    }
    Ok(())
}

pub fn list() -> Vec<TrashItem> {
    list_in(&trash_dir()).iter().map(TrashItem::from).collect()
}

/// Restore an entry (DB row and live config) and remove it from the trash.
pub fn restore(state: &AppState, id: &str) -> Result<(), AppError> {
    let dir = trash_dir();
    let entry = get_in(&dir, id)?;
    match entry.kind {
        TrashKind::Provider => {
            let app = entry
                .app
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("trash entry has no app".into()))?;
            let app_type: AppType = app.parse()?;
            let provider: Provider = serde_json::from_value(entry.payload.clone())
                .map_err(|e| AppError::Message(format!("corrupt provider snapshot: {e}")))?;
            if state
                .db
                .get_provider_by_id(&provider.id, app_type.as_str())?
                .is_some()
            {
                return Err(AppError::InvalidInput(format!(
                    "provider {} already exists",
                    provider.id
                )));
            }
            let add_to_live = app_type.is_additive_mode();
            ProviderService::add(state, app_type, provider, add_to_live)?;
        }
        TrashKind::Mcp => {
            let server: McpServer = serde_json::from_value(entry.payload.clone())
                .map_err(|e| AppError::Message(format!("corrupt MCP snapshot: {e}")))?;
            if state.db.get_all_mcp_servers()?.contains_key(&server.id) {
                return Err(AppError::InvalidInput(format!(
                    "MCP server {} already exists",
                    server.id
                )));
            }
            McpService::upsert_server(state, server)?;
        }
        TrashKind::Prompt => restore_prompt(state, &entry)?,
        TrashKind::Skill => restore_skill(state, &dir, &entry)?,
        TrashKind::Profile => restore_profile(state, &entry)?,
        TrashKind::UniversalProvider => restore_universal(state, &entry)?,
        TrashKind::Session => crate::session_manager::cleanup::restore_entry(&dir, &entry)?,
    }
    remove_in(&dir, id)
}

/// Restore several entries (one undo for a bulk delete, UX-05). Returns the
/// ids that could not be restored with the reason; the others are restored.
pub fn restore_many(state: &AppState, ids: &[String]) -> Vec<(String, String)> {
    ids.iter()
        .filter_map(|id| {
            restore(state, id)
                .err()
                .map(|e| (id.clone(), e.to_string()))
        })
        .collect()
}

pub fn delete_permanently(id: &str) -> Result<(), AppError> {
    remove_in(&trash_dir(), id)
}

pub fn empty() -> Result<usize, AppError> {
    let dir = trash_dir();
    let mut n = 0;
    for e in list_in(&dir) {
        remove_in(&dir, &e.id)?;
        n += 1;
    }
    Ok(n)
}

pub fn purge_expired() -> usize {
    purge_expired_in(&trash_dir(), now_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn put_list_get_remove_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let e = put_in(
            dir.path(),
            TrashKind::Provider,
            Some("claude"),
            "p1",
            "One",
            json!({"id": "p1"}),
        )
        .unwrap();
        let listed = list_in(dir.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].item_id, "p1");
        assert_eq!(get_in(dir.path(), &e.id).unwrap().payload["id"], "p1");
        remove_in(dir.path(), &e.id).unwrap();
        assert!(list_in(dir.path()).is_empty());
        // Removing twice is fine.
        remove_in(dir.path(), &e.id).unwrap();
    }

    #[test]
    fn rejects_path_traversal_ids() {
        let dir = tempfile::tempdir().unwrap();
        assert!(get_in(dir.path(), "../etc/passwd").is_err());
        assert!(remove_in(dir.path(), "a/b").is_err());
        assert!(remove_in(dir.path(), "").is_err());
    }

    #[test]
    fn purge_removes_only_expired_and_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = put_in(dir.path(), TrashKind::Mcp, None, "m1", "m", json!({})).unwrap();
        let old = put_in(dir.path(), TrashKind::Mcp, None, "m2", "m", json!({})).unwrap();
        // Age the second entry past retention.
        let mut aged = get_in(dir.path(), &old.id).unwrap();
        aged.deleted_at -= (TRASH_RETENTION_DAYS + 1) * 86_400;
        crate::config::atomic_write(
            &entry_path(dir.path(), &old.id).unwrap(),
            &serde_json::to_vec(&aged).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.path().join("garbage.json"), b"not json").unwrap();

        let removed = purge_expired_in(dir.path(), now_secs());
        assert_eq!(removed, 2);
        let left = list_in(dir.path());
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, fresh.id);
    }

    #[test]
    fn item_summary_has_expiry_and_no_payload() {
        let dir = tempfile::tempdir().unwrap();
        let e = put_in(
            dir.path(),
            TrashKind::Provider,
            Some("codex"),
            "p",
            "P",
            json!({"secret": "sk-x"}),
        )
        .unwrap();
        let item = TrashItem::from(&e);
        assert_eq!(
            item.expires_at - item.deleted_at,
            TRASH_RETENTION_DAYS * 86_400
        );
        let s = serde_json::to_string(&item).unwrap();
        assert!(!s.contains("sk-x"));
    }

    #[test]
    fn removing_or_purging_a_skill_entry_drops_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let e = put_in(dir.path(), TrashKind::Skill, None, "s", "S", json!({})).unwrap();
        let files = files_dir(dir.path(), &e.id).unwrap();
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("SKILL.md"), b"x").unwrap();
        remove_in(dir.path(), &e.id).unwrap();
        assert!(!files.exists());

        // An orphaned files dir is cleaned up by the purge.
        std::fs::create_dir_all(dir.path().join("abc.files")).unwrap();
        purge_expired_in(dir.path(), now_secs());
        assert!(!dir.path().join("abc.files").exists());
    }
}

#[cfg(test)]
#[path = "trash_tests.rs"]
mod kind_tests;

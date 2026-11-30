//! Trash for destructive actions (FEAT-16).
//!
//! Deleted providers and MCP servers are snapshotted as JSON files under
//! `<app config dir>/trash/` so they can be restored from the UI. Entries are
//! purged after [`TRASH_RETENTION_DAYS`]. Snapshots may contain API keys, so
//! they are written with `atomic_write` (0600 for new files on Unix).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::{McpService, ProviderService};
use crate::store::AppState;

/// How long trashed items are kept before being purged.
pub const TRASH_RETENTION_DAYS: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrashKind {
    Provider,
    Mcp,
}

/// A trashed item. `payload` is the full serialized object.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub id: String,
    pub kind: TrashKind,
    /// App id for providers; `None` for MCP servers.
    pub app: Option<String>,
    pub item_id: String,
    pub name: String,
    /// Unix seconds.
    pub deleted_at: i64,
    pub payload: Value,
}

/// Summary sent to the UI (no payload, which may hold secrets).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    pub id: String,
    pub kind: TrashKind,
    pub app: Option<String>,
    pub item_id: String,
    pub name: String,
    pub deleted_at: i64,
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
    for e in read.flatten() {
        let path = e.path();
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
}

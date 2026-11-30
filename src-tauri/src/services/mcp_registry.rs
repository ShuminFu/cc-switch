//! MCP server registry (PL-12).
//!
//! A list of well-known MCP servers the UI can browse. It comes from a
//! user-configurable URL (`mcp_registry_url` in the `settings` table) in the
//! `cc-switch-mcp-registry` format, falls back to the last good download
//! (`<data>/mcp-registry/registry.json`) and then to the copy bundled in the
//! binary, so browsing works offline. Entries are only ever *shown*: adding
//! one opens the normal MCP form; nothing is installed or started.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::database::Database;
use crate::error::AppError;

pub const REGISTRY_FORMAT: &str = "cc-switch-mcp-registry";
/// `settings` key of the registry URL.
pub const URL_SETTING: &str = "mcp_registry_url";
const BUNDLED: &str = include_str!("../resources/mcp_registry.json");
const MAX_REGISTRY_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub homepage: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Server spec in the same shape as `McpServer.server`.
    #[cfg_attr(test, ts(type = "Record<string, unknown>"))]
    pub server: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRegistry {
    format: String,
    #[serde(default)]
    version: u64,
    #[serde(default)]
    servers: Vec<Value>,
}

/// What the UI shows.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryInfo {
    /// `remote` (just downloaded), `cache` (last good download) or `bundled`.
    pub source: String,
    pub url: Option<String>,
    /// Why the remote list is not shown (download or validation failure).
    pub error: Option<String>,
    pub servers: Vec<McpRegistryEntry>,
}

/// Is `spec` a server we can describe: stdio with a command, or http/sse
/// with an http(s) URL.
fn valid_spec(spec: &Value) -> bool {
    let Some(obj) = spec.as_object() else {
        return false;
    };
    match obj.get("type").and_then(Value::as_str).unwrap_or("stdio") {
        "stdio" => obj
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(|c| !c.trim().is_empty()),
        "http" | "sse" => obj
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|u| u.starts_with("https://") || u.starts_with("http://")),
        _ => false,
    }
}

/// Parse a registry document. Invalid entries are skipped (a broken entry
/// must not hide the rest); a wrong `format` rejects the whole document.
pub fn parse(data: &[u8]) -> Result<Vec<McpRegistryEntry>, AppError> {
    let raw: RawRegistry = serde_json::from_slice(data)
        .map_err(|e| AppError::InvalidInput(format!("MCP registry: {e}")))?;
    if raw.format != REGISTRY_FORMAT {
        return Err(AppError::InvalidInput(format!(
            "MCP registry: unexpected format '{}'",
            raw.format
        )));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for value in raw.servers.into_iter().take(MAX_ENTRIES) {
        let Ok(entry) = serde_json::from_value::<McpRegistryEntry>(value) else {
            continue;
        };
        let id_ok = !entry.id.is_empty()
            && entry.id.len() <= 64
            && entry
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if id_ok && valid_spec(&entry.server) && seen.insert(entry.id.clone()) {
            out.push(entry);
        }
    }
    Ok(out)
}

pub fn bundled() -> Vec<McpRegistryEntry> {
    parse(BUNDLED.as_bytes()).unwrap_or_default()
}

fn cache_path(dir: &Path) -> PathBuf {
    dir.join("registry.json")
}

pub fn cache_dir() -> PathBuf {
    crate::config::cc_switch_data_dir().join("mcp-registry")
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    url: String,
    registry: Value,
}

fn read_cache(dir: &Path, url: &str) -> Option<Vec<McpRegistryEntry>> {
    let text = std::fs::read_to_string(cache_path(dir)).ok()?;
    let cache: CacheFile = serde_json::from_str(&text).ok()?;
    if cache.url != url {
        return None;
    }
    parse(cache.registry.to_string().as_bytes()).ok()
}

fn write_cache(dir: &Path, url: &str, data: &[u8]) -> Result<(), AppError> {
    let registry: Value =
        serde_json::from_slice(data).map_err(|e| AppError::InvalidInput(e.to_string()))?;
    let body = serde_json::to_vec(&CacheFile {
        url: url.to_string(),
        registry,
    })
    .map_err(|source| AppError::JsonSerialize { source })?;
    std::fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
    crate::config::atomic_write(&cache_path(dir), &body)
}

pub fn get_url(db: &Database) -> Result<Option<String>, AppError> {
    Ok(db
        .get_setting(URL_SETTING)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

/// Save the registry URL (`None` / empty = bundled list only).
pub fn set_url(db: &Database, url: Option<&str>) -> Result<(), AppError> {
    let url = url.map(str::trim).unwrap_or("");
    if !(url.is_empty() || url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::InvalidInput(
            "MCP registry URL must start with https:// or http://".into(),
        ));
    }
    db.set_setting(URL_SETTING, url)
}

/// Combine a download result with the fallbacks. Pure, for tests.
pub fn resolve(
    dir: &Path,
    url: Option<&str>,
    download: Option<Result<Vec<u8>, AppError>>,
) -> McpRegistryInfo {
    let info = |source: &str, error: Option<String>, servers| McpRegistryInfo {
        source: source.to_string(),
        url: url.map(str::to_string),
        error,
        servers,
    };
    let Some(url) = url else {
        return info("bundled", None, bundled());
    };
    let mut error = None;
    if let Some(result) = download {
        match result.and_then(|data| parse(&data).map(|servers| (data, servers))) {
            Ok((data, servers)) => {
                if let Err(e) = write_cache(dir, url, &data) {
                    log::warn!("[mcp-registry] cache not written: {e}");
                }
                return info("remote", None, servers);
            }
            Err(e) => error = Some(e.to_string()),
        }
    }
    match read_cache(dir, url) {
        Some(servers) => info("cache", error, servers),
        None => info("bundled", error, bundled()),
    }
}

async fn fetch(url: &str) -> Result<Vec<u8>, AppError> {
    let resp = crate::proxy::http_client::get()
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| AppError::Message(format!("MCP registry download failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "MCP registry download failed: HTTP {}",
            resp.status()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Message(format!("MCP registry download failed: {e}")))?;
    if bytes.len() > MAX_REGISTRY_BYTES {
        return Err(AppError::Message("MCP registry is too large".into()));
    }
    Ok(bytes.to_vec())
}

/// The registry list. `refresh` downloads the configured URL first.
pub async fn load(db: &Database, refresh: bool) -> Result<McpRegistryInfo, AppError> {
    let url = get_url(db)?;
    let download = match (&url, refresh) {
        (Some(u), true) => Some(fetch(u).await),
        _ => None,
    };
    Ok(resolve(&cache_dir(), url.as_deref(), download))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(servers: Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "format": REGISTRY_FORMAT, "version": 2, "servers": servers
        }))
        .unwrap()
    }

    #[test]
    fn bundled_registry_is_valid_and_complete() {
        let raw: RawRegistry = serde_json::from_str(BUNDLED).unwrap();
        assert_eq!(
            bundled().len(),
            raw.servers.len(),
            "no bundled entry is dropped"
        );
        assert!(bundled().len() >= 5);
    }

    #[test]
    fn invalid_entries_are_skipped_not_fatal() {
        let servers = parse(&doc(serde_json::json!([
            {"id": "ok", "name": "OK", "server": {"type": "stdio", "command": "x"}},
            {"id": "ok", "name": "dup", "server": {"type": "stdio", "command": "x"}},
            {"id": "no-cmd", "name": "x", "server": {"type": "stdio"}},
            {"id": "bad url", "name": "x", "server": {"type": "http", "url": "ftp://x"}},
            {"id": "../evil", "name": "x", "server": {"type": "stdio", "command": "x"}},
            {"name": "missing id"},
            {"id": "web", "name": "Web", "server": {"type": "http", "url": "https://h/mcp"}}
        ])))
        .unwrap();
        let ids: Vec<_> = servers.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["ok", "web"]);
    }

    #[test]
    fn wrong_format_is_rejected() {
        let err = parse(br#"{"format":"other","servers":[]}"#).unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
    }

    #[test]
    fn falls_back_to_cache_then_bundled() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://example.test/registry.json";
        // No URL configured: bundled.
        assert_eq!(resolve(dir.path(), None, None).source, "bundled");
        // Offline before any download: bundled, with the error.
        let offline = || Some(Err(AppError::Message("offline".into())));
        let info = resolve(dir.path(), Some(url), offline());
        assert_eq!(info.source, "bundled");
        assert!(info.error.as_deref().unwrap().contains("offline"));
        // A good download is used and cached.
        let good = doc(serde_json::json!([
            {"id": "remote-one", "name": "R", "server": {"command": "r"}}
        ]));
        let info = resolve(dir.path(), Some(url), Some(Ok(good)));
        assert_eq!(info.source, "remote");
        assert_eq!(info.servers[0].id, "remote-one");
        // Later failures (download or garbage) fall back to the cache.
        let info = resolve(dir.path(), Some(url), offline());
        assert_eq!((info.source.as_str(), info.servers.len()), ("cache", 1));
        let info = resolve(dir.path(), Some(url), Some(Ok(b"<html>".to_vec())));
        assert_eq!(info.source, "cache");
        // The cache belongs to its URL.
        let info = resolve(dir.path(), Some("https://other.test/r.json"), None);
        assert_eq!(info.source, "bundled");
    }

    #[test]
    fn url_setting_round_trips_and_is_validated() {
        let db = Database::memory().unwrap();
        assert_eq!(get_url(&db).unwrap(), None);
        set_url(&db, Some(" https://example.test/r.json ")).unwrap();
        assert_eq!(
            get_url(&db).unwrap().as_deref(),
            Some("https://example.test/r.json")
        );
        assert!(set_url(&db, Some("file:///etc/passwd")).is_err());
        set_url(&db, None).unwrap();
        assert_eq!(get_url(&db).unwrap(), None);
    }
}

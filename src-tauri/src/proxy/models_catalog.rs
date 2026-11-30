//! Cached Codex `/v1/models` catalog (CCS-516).
//!
//! Codex probes `/v1/models` at startup and on reconnects. The answer depends
//! on two files — the live `config.toml` (does it still point at the
//! cc-switch-owned catalog?) and the catalog itself — so it is cached and only
//! re-read when either file's modification time or size changes.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

/// `(mtime, len)` of a file; `None` when it does not exist.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

struct Entry {
    config_stamp: Stamp,
    catalog_path: Option<PathBuf>,
    catalog_stamp: Stamp,
    catalog: Value,
}

/// mtime-keyed cache of the served model catalog.
#[derive(Default)]
pub struct ModelsCatalogCache {
    entry: Mutex<Option<Entry>>,
    loads: AtomicU64,
}

impl ModelsCatalogCache {
    /// Number of times the files were actually read (observability / tests).
    #[cfg(test)]
    pub fn load_count(&self) -> u64 {
        self.loads.load(Ordering::Relaxed)
    }

    /// The catalog to serve for the Codex config at `config_path`, whose
    /// cc-switch-owned catalog file is `generated_path`.
    pub fn get(&self, config_path: &Path, generated_path: &Path) -> Value {
        let config_stamp = stamp(config_path);
        let mut entry = self.entry.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = entry.as_ref() {
            let catalog_stamp = cached.catalog_path.as_deref().and_then(stamp);
            if cached.config_stamp == config_stamp && cached.catalog_stamp == catalog_stamp {
                return cached.catalog.clone();
            }
        }

        self.loads.fetch_add(1, Ordering::Relaxed);
        let active_catalog_path = match std::fs::read_to_string(config_path) {
            Ok(config_text) => {
                crate::codex_config::resolve_cc_switch_catalog_path(&config_text, generated_path)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                crate::codex_config::resolve_cc_switch_catalog_path("", generated_path)
            }
            Err(_) => None,
        };
        let catalog_stamp = active_catalog_path.as_deref().and_then(stamp);
        let catalog = match active_catalog_path.as_ref().filter(|path| path.exists()) {
            Some(catalog_path) => {
                let text = std::fs::read_to_string(catalog_path).unwrap_or_default();
                serde_json::from_str(&text).unwrap_or(json!({"models": []}))
            }
            None => {
                if active_catalog_path.is_none() {
                    log::debug!(
                        "[models] stale guard: catalog not served (model_catalog_json not set to cc-switch catalog)"
                    );
                }
                json!({"models": []})
            }
        };
        *entry = Some(Entry {
            config_stamp,
            catalog_path: active_catalog_path,
            catalog_stamp,
            catalog: catalog.clone(),
        });
        catalog
    }
}

/// Process-wide cache used by the `/v1/models` handler.
pub fn global() -> &'static ModelsCatalogCache {
    static CACHE: std::sync::OnceLock<ModelsCatalogCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(ModelsCatalogCache::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_config(dir: &Path, catalog: &Path) -> PathBuf {
        let config = dir.join("config.toml");
        std::fs::write(
            &config,
            format!("model_catalog_json = {:?}\n", catalog.to_string_lossy()),
        )
        .unwrap();
        config
    }

    #[test]
    fn repeated_requests_are_served_from_cache_until_a_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = dir
            .path()
            .join(crate::codex_config::CC_SWITCH_CODEX_MODEL_CATALOG_FILENAME);
        std::fs::write(&catalog, r#"{"models":[{"slug":"a"}]}"#).unwrap();
        let config = write_config(dir.path(), &catalog);
        let cache = ModelsCatalogCache::default();

        let first = cache.get(&config, &catalog);
        for _ in 0..100 {
            assert_eq!(cache.get(&config, &catalog), first);
        }
        assert_eq!(cache.load_count(), 1, "files read once");

        // A changed catalog (different size) is picked up.
        std::fs::write(&catalog, r#"{"models":[{"slug":"a"},{"slug":"b"}]}"#).unwrap();
        let second = cache.get(&config, &catalog);
        assert_eq!(second["models"].as_array().unwrap().len(), 2);
        assert_eq!(cache.load_count(), 2);
    }

    #[test]
    fn foreign_catalog_reference_serves_an_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = dir
            .path()
            .join(crate::codex_config::CC_SWITCH_CODEX_MODEL_CATALOG_FILENAME);
        std::fs::write(&catalog, r#"{"models":[{"slug":"a"}]}"#).unwrap();
        let config = dir.path().join("config.toml");
        std::fs::write(&config, "model_catalog_json = \"/elsewhere/models.json\"\n").unwrap();
        let cache = ModelsCatalogCache::default();
        assert_eq!(cache.get(&config, &catalog), json!({"models": []}));
    }
}

//! Per-app MCP targets: one implementation per app that owns a live MCP config.
//!
//! A [`McpTarget`] loads the app's live file **once** into a [`McpLiveDoc`];
//! callers apply any number of upserts / disables / removals to that document
//! and then [`McpLiveDoc::save`] it, which writes the file at most once and
//! not at all when nothing changed. The same document also reads the live
//! servers back in the unified format (import / conflict detection), so a
//! projection never parses the file twice.
//!
//! Adding a target means one `impl McpTarget` (next to the app's converters)
//! plus one line in [`TARGETS`].

use std::path::PathBuf;

use serde_json::Value;

use crate::app_config::{AppType, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::ImportSkips;

/// An app whose live config CC Switch projects MCP servers into.
pub(crate) trait McpTarget: Sync {
    /// The app this target writes.
    fn app(&self) -> AppType;

    /// Whether the app is set up locally. When `false`, writes are skipped
    /// entirely (no file or directory is created); reading still works.
    fn should_sync(&self) -> bool;

    /// The live file this target edits. [`edit_target`] holds its
    /// [`crate::config::lock_config_file`] lock from load through save, the
    /// same lock the app's provider writers take (CCS-251).
    fn config_path(&self) -> PathBuf;

    /// Whether [`McpLiveDoc::disable`] keeps the entry (native `enabled: false`)
    /// instead of removing it. Such entries are also cleaned up on delete even
    /// when the server is no longer enabled for the app.
    fn keeps_disabled_entries(&self) -> bool {
        false
    }

    /// Read the live config once. Fails when the file cannot be read; parse
    /// errors may be deferred to the first operation that needs the content.
    fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError>;
}

/// A loaded live MCP config. All edits stay in memory until [`Self::save`].
pub(crate) trait McpLiveDoc {
    /// Live servers in the unified format, as loaded (edits are not reflected).
    /// Entries that cannot be imported are appended to `skips`.
    fn read_servers(&self, skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError>;

    /// Add or replace `id` with the unified `spec`, enabling it for this app.
    fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError>;

    /// Stop the server in this app while CC Switch still knows it. Apps with a
    /// native `enabled` switch keep the entry (and their own fields) and turn
    /// it off; the default removes the entry.
    fn disable(&mut self, id: &str) -> Result<(), AppError> {
        self.remove(id)
    }

    /// Remove the entry for `id`, if present.
    fn remove(&mut self, id: &str) -> Result<(), AppError>;

    /// Write the file if anything changed. Returns whether a write happened.
    fn save(self: Box<Self>) -> Result<bool, AppError>;
}

/// Every MCP target, in import order. Claude Desktop and OpenClaw have no
/// CC Switch MCP sync and therefore no entry.
static TARGETS: &[&dyn McpTarget] = &[
    &super::claude::ClaudeTarget,
    &super::codex::CodexTarget,
    &super::gemini::GeminiTarget,
    &super::grokbuild::GrokBuildTarget,
    &super::opencode::OpenCodeTarget,
    &super::hermes::HermesTarget,
];

/// All registered targets, in import order.
pub(crate) fn targets() -> &'static [&'static dyn McpTarget] {
    TARGETS
}

/// The target for `app`, or `None` when the app has no live MCP config.
pub(crate) fn target(app: &AppType) -> Option<&'static dyn McpTarget> {
    TARGETS.iter().copied().find(|t| &t.app() == app)
}

/// Load `target` once, apply `ops`, and save once. Does nothing (and creates
/// nothing) when the app is not set up locally.
///
/// The file's lock is held from load through save, so concurrent edits of the
/// same file (two toggles, or a toggle and a provider write) run one after the
/// other instead of both starting from the same content (CCS-251).
pub(crate) fn edit_target(
    target: &dyn McpTarget,
    ops: impl FnOnce(&mut dyn McpLiveDoc) -> Result<(), AppError>,
) -> Result<bool, AppError> {
    if !target.should_sync() {
        return Ok(false);
    }
    let _guard = crate::config::lock_config_file(&target.config_path());
    let mut doc = target.load()?;
    ops(doc.as_mut())?;
    doc.save()
}

/// Run one of the legacy `import_from_*` routines into a scratch config and
/// return the servers it produced, sorted by id.
pub(crate) fn servers_from_import(
    import: impl FnOnce(&mut MultiAppConfig) -> Result<usize, AppError>,
) -> Result<Vec<McpServer>, AppError> {
    let mut temp_config = MultiAppConfig::default();
    import(&mut temp_config)?;
    let mut servers: Vec<McpServer> = temp_config
        .mcp
        .servers
        .map(|m| m.into_values().collect())
        .unwrap_or_default();
    servers.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(servers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// A target that only logs `<name> load` / `<name> save`.
    struct LoggingTarget {
        name: &'static str,
        path: PathBuf,
        log: Arc<Mutex<Vec<String>>>,
    }

    struct LoggingDoc {
        name: &'static str,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl McpTarget for LoggingTarget {
        fn app(&self) -> AppType {
            AppType::Claude
        }
        fn should_sync(&self) -> bool {
            true
        }
        fn config_path(&self) -> PathBuf {
            self.path.clone()
        }
        fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
            self.log.lock().unwrap().push(format!("{} load", self.name));
            Ok(Box::new(LoggingDoc {
                name: self.name,
                log: Arc::clone(&self.log),
            }))
        }
    }

    impl McpLiveDoc for LoggingDoc {
        fn read_servers(&self, _skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError> {
            Ok(Vec::new())
        }
        fn upsert(&mut self, _id: &str, _spec: &Value) -> Result<(), AppError> {
            Ok(())
        }
        fn remove(&mut self, _id: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn save(self: Box<Self>) -> Result<bool, AppError> {
            self.log.lock().unwrap().push(format!("{} save", self.name));
            Ok(true)
        }
    }

    #[test]
    fn edits_of_one_file_do_not_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let target = |name| LoggingTarget {
            name,
            path: dir.path().join("live.json"),
            log: Arc::clone(&log),
        };
        let (first, second) = (target("first"), target("second"));
        let (loaded_tx, loaded_rx) = std::sync::mpsc::channel();

        std::thread::scope(|scope| {
            scope.spawn(|| {
                edit_target(&first, |_doc| {
                    loaded_tx.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(150));
                    Ok(())
                })
                .unwrap();
            });
            loaded_rx.recv().unwrap();
            edit_target(&second, |_doc| Ok(())).unwrap();
        });

        // The second edit loads only after the first one saved, so it starts
        // from the first one's result instead of overwriting it.
        assert_eq!(
            *log.lock().unwrap(),
            ["first load", "first save", "second load", "second save"]
        );
    }

    #[test]
    fn registry_has_one_target_per_mcp_app_in_import_order() {
        let apps: Vec<AppType> = targets().iter().map(|t| t.app()).collect();
        assert_eq!(
            apps,
            vec![
                AppType::Claude,
                AppType::Codex,
                AppType::Gemini,
                AppType::GrokBuild,
                AppType::OpenCode,
                AppType::Hermes,
            ]
        );
        assert!(target(&AppType::ClaudeDesktop).is_none());
        assert!(target(&AppType::OpenClaw).is_none());
        for app in apps {
            assert_eq!(target(&app).map(|t| t.app()), Some(app));
        }
    }
}

//! `SessionProvider` abstraction and registry (CCS-210, PRD §6.1).
//!
//! Every CLI whose sessions the session manager understands implements
//! [`SessionProvider`] in its own file under `providers/`, and is listed once in
//! [`registry`]. Fan-out scanning, message loading, deletion and resume
//! dispatch all go through the registry instead of hand-written `match`es.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use super::providers::{claude, codex, gemini, grokbuild, hermes, openclaw, opencode};
use super::{SessionMessage, SessionMeta};

/// What a terminal needs to resume a session: a validated session id, the
/// working directory and the backend-built command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeSpec {
    pub provider_id: String,
    pub session_id: String,
    pub cwd: Option<String>,
    pub command: String,
}

pub trait SessionProvider: Send + Sync {
    /// Stable provider id (matches `SessionMeta::provider_id`).
    fn id(&self) -> &'static str;

    /// Directories that contain this provider's session files. Deletion is only
    /// permitted for paths below one of these roots.
    fn roots(&self) -> Vec<PathBuf>;

    /// Scan all sessions of this provider.
    fn scan(&self) -> Result<Vec<SessionMeta>, String>;

    /// Load a session transcript identified by its `source_path`.
    fn load_messages(&self, source_path: &str) -> Result<Vec<SessionMessage>, String>;

    /// Delete a file-backed session whose `source` was validated to live below
    /// `root` (both canonicalized).
    fn delete_session(&self, root: &Path, source: &Path, session_id: &str) -> Result<bool, String>;

    /// Files and directories that [`Self::delete_session`] removes; the
    /// trash (CCS-722) copies them first so the session can be restored.
    fn trash_paths(&self, _root: &Path, source: &Path, _session_id: &str) -> Vec<PathBuf> {
        vec![source.to_path_buf()]
    }

    /// Delete a session that is not backed by a file below `roots()` (e.g. a
    /// row in the provider's SQLite store, `sqlite:` source paths). Returns
    /// `None` when `source_path` is not such a virtual source.
    fn delete_virtual_session(
        &self,
        _session_id: &str,
        _source_path: &str,
    ) -> Option<Result<bool, String>> {
        None
    }

    /// The validated SQLite store of a virtual session (`sqlite:` source),
    /// so the trash (CCS-722) can move its rows out and back. `None` when
    /// `source_path` is not such a source.
    fn virtual_session_store(
        &self,
        _session_id: &str,
        _source_path: &str,
    ) -> Option<Result<super::sqlite_rows::SqliteSessionStore, String>> {
        None
    }

    /// Build the resume specification for a session, if the provider's CLI
    /// supports resuming. The session id is validated by the backend.
    fn resume_spec(&self, session_id: &str, cwd: Option<&str>) -> Option<ResumeSpec> {
        let command = super::resume::build_resume_command_in(self.id(), session_id, cwd)?;
        Some(ResumeSpec {
            provider_id: self.id().to_string(),
            session_id: session_id.to_string(),
            cwd: cwd.map(str::to_string),
            command,
        })
    }
}

static PROVIDERS: &[&dyn SessionProvider] = &[
    &codex::CodexSessions,
    &claude::ClaudeSessions,
    &opencode::OpenCodeSessions,
    &openclaw::OpenClawSessions,
    &gemini::GeminiSessions,
    &hermes::HermesSessions,
    &grokbuild::GrokBuildSessions,
];

/// All registered session providers.
pub fn registry() -> &'static [&'static dyn SessionProvider] {
    PROVIDERS
}

/// Look up a provider by id.
pub fn provider(provider_id: &str) -> Result<&'static dyn SessionProvider, String> {
    PROVIDERS
        .iter()
        .copied()
        .find(|p| p.id() == provider_id)
        .ok_or_else(|| format!("Unsupported provider: {provider_id}"))
}

/// Per-provider outcome of a scan (PRD §8.2: one broken data source must not
/// hide the others, and its error must be visible).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SessionProviderScanStatus"))]
#[serde(rename_all = "camelCase")]
pub struct ProviderScanResult {
    pub provider_id: String,
    #[serde(skip)]
    pub sessions: Vec<SessionMeta>,
    pub session_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// Check that every existing root is readable; an unreadable root would
/// otherwise silently produce an empty list.
fn check_roots_readable(provider: &dyn SessionProvider) -> Result<(), String> {
    for root in provider.roots() {
        if !root.exists() {
            continue;
        }
        if let Err(e) = std::fs::read_dir(&root) {
            return Err(format!("Cannot read {}: {e}", root.display()));
        }
    }
    Ok(())
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Scan one provider, converting failures and panics into an error entry.
pub fn scan_provider(provider: &dyn SessionProvider) -> ProviderScanResult {
    let started = Instant::now();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        check_roots_readable(provider)?;
        provider.scan()
    }))
    .unwrap_or_else(|payload| Err(format!("Session scan panicked: {}", panic_message(payload))));

    let duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    match outcome {
        Ok(sessions) => ProviderScanResult {
            provider_id: provider.id().to_string(),
            session_count: sessions.len(),
            sessions,
            error: None,
            duration_ms,
        },
        Err(error) => {
            log::warn!("[sessions] {} scan failed: {error}", provider.id());
            ProviderScanResult {
                provider_id: provider.id().to_string(),
                sessions: Vec::new(),
                session_count: 0,
                error: Some(error),
                duration_ms,
            }
        }
    }
}

/// Scan the given providers in parallel.
pub fn scan_providers(providers: &[&dyn SessionProvider]) -> Vec<ProviderScanResult> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = providers
            .iter()
            .map(|provider| (provider.id(), scope.spawn(move || scan_provider(*provider))))
            .collect();
        handles
            .into_iter()
            .map(|(id, handle)| {
                handle.join().unwrap_or_else(|payload| ProviderScanResult {
                    provider_id: id.to_string(),
                    sessions: Vec::new(),
                    session_count: 0,
                    error: Some(format!(
                        "Session scan thread panicked: {}",
                        panic_message(payload)
                    )),
                    duration_ms: 0,
                })
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Failing;
    impl SessionProvider for Failing {
        fn id(&self) -> &'static str {
            "failing"
        }
        fn roots(&self) -> Vec<PathBuf> {
            Vec::new()
        }
        fn scan(&self) -> Result<Vec<SessionMeta>, String> {
            Err("database is locked".to_string())
        }
        fn load_messages(&self, _: &str) -> Result<Vec<SessionMessage>, String> {
            Ok(Vec::new())
        }
        fn delete_session(&self, _: &Path, _: &Path, _: &str) -> Result<bool, String> {
            Ok(false)
        }
    }

    struct Panicking;
    impl SessionProvider for Panicking {
        fn id(&self) -> &'static str {
            "panicking"
        }
        fn roots(&self) -> Vec<PathBuf> {
            Vec::new()
        }
        fn scan(&self) -> Result<Vec<SessionMeta>, String> {
            panic!("corrupt index")
        }
        fn load_messages(&self, _: &str) -> Result<Vec<SessionMessage>, String> {
            Ok(Vec::new())
        }
        fn delete_session(&self, _: &Path, _: &Path, _: &str) -> Result<bool, String> {
            Ok(false)
        }
    }

    struct Working;
    impl SessionProvider for Working {
        fn id(&self) -> &'static str {
            "working"
        }
        fn roots(&self) -> Vec<PathBuf> {
            Vec::new()
        }
        fn scan(&self) -> Result<Vec<SessionMeta>, String> {
            Ok(vec![SessionMeta {
                provider_id: "working".into(),
                session_id: "s1".into(),
                title: None,
                summary: None,
                project_dir: None,
                created_at: None,
                last_active_at: None,
                source_path: None,
                resume_command: None,
            }])
        }
        fn load_messages(&self, _: &str) -> Result<Vec<SessionMessage>, String> {
            Ok(Vec::new())
        }
        fn delete_session(&self, _: &Path, _: &Path, _: &str) -> Result<bool, String> {
            Ok(false)
        }
    }

    #[test]
    fn scan_reports_errors_per_provider_without_hiding_others() {
        let results = scan_providers(&[&Failing, &Panicking, &Working]);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].error.as_deref(), Some("database is locked"));
        assert!(results[1]
            .error
            .as_deref()
            .is_some_and(|e| e.contains("corrupt index")));
        assert!(results[2].error.is_none());
        assert_eq!(results[2].session_count, 1);
    }

    #[test]
    fn registry_ids_are_unique_and_resolvable() {
        let mut ids: Vec<_> = registry().iter().map(|p| p.id()).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
        for id in ids {
            assert_eq!(provider(id).unwrap().id(), id);
        }
        assert!(provider("nope").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_root_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(&locked).is_ok() {
            // Running as root: permissions are not enforced, nothing to test.
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }

        struct Locked(PathBuf);
        impl SessionProvider for Locked {
            fn id(&self) -> &'static str {
                "locked"
            }
            fn roots(&self) -> Vec<PathBuf> {
                vec![self.0.clone()]
            }
            fn scan(&self) -> Result<Vec<SessionMeta>, String> {
                Ok(Vec::new())
            }
            fn load_messages(&self, _: &str) -> Result<Vec<SessionMessage>, String> {
                Ok(Vec::new())
            }
            fn delete_session(&self, _: &Path, _: &Path, _: &str) -> Result<bool, String> {
                Ok(false)
            }
        }
        let result = scan_provider(&Locked(locked.clone()));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.error.is_some());
    }
}

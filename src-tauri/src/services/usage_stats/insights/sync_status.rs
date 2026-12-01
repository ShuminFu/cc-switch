//! In-memory record of the latest session-log sync per source (USE-F6).
//!
//! The periodic sync used to drop `SessionSyncResult.errors`; every sync
//! entry point now reports here, and the data-quality panel reads it. Not
//! persisted: the first sync after start refills it within a minute.

use crate::error::AppError;
use crate::services::session_usage::SessionSyncResult;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

/// Errors kept per source (the most recent run's first N).
const MAX_ERRORS: usize = 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SourceSyncStatus {
    pub last_run_at: i64,
    pub last_success_at: Option<i64>,
    pub imported: u32,
    pub skipped: u32,
    pub files_scanned: u32,
    pub error_count: u32,
    pub errors: Vec<String>,
}

static STATUS: LazyLock<Mutex<BTreeMap<String, SourceSyncStatus>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

/// Record one sync run of `source` (claude / codex / gemini / opencode).
pub(crate) fn record(source: &str, result: &Result<SessionSyncResult, AppError>) {
    record_at(source, result, chrono::Utc::now().timestamp());
}

pub(crate) fn record_at(source: &str, result: &Result<SessionSyncResult, AppError>, now: i64) {
    let Ok(mut map) = STATUS.lock() else { return };
    let entry = map.entry(source.to_string()).or_default();
    entry.last_run_at = now;
    match result {
        Ok(r) => {
            entry.imported = r.imported;
            entry.skipped = r.skipped;
            entry.files_scanned = r.files_scanned;
            entry.error_count = r.errors.len() as u32;
            entry.errors = r.errors.iter().take(MAX_ERRORS).cloned().collect();
            if r.errors.is_empty() {
                entry.last_success_at = Some(now);
            }
        }
        Err(e) => {
            entry.error_count = 1;
            entry.errors = vec![e.to_string()];
        }
    }
}

pub(crate) fn snapshot() -> BTreeMap<String, SourceSyncStatus> {
    STATUS.lock().map(|m| m.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_errors_of_the_latest_run_and_last_success() {
        let ok = Ok(SessionSyncResult {
            imported: 3,
            skipped: 1,
            files_scanned: 4,
            errors: vec![],
        });
        record_at("test-source-a", &ok, 100);
        let bad = Ok(SessionSyncResult {
            imported: 0,
            skipped: 0,
            files_scanned: 30,
            errors: (0..30).map(|i| format!("file {i}: bad json")).collect(),
        });
        record_at("test-source-a", &bad, 200);
        let s = snapshot()["test-source-a"].clone();
        assert_eq!(s.last_run_at, 200);
        assert_eq!(s.last_success_at, Some(100));
        assert_eq!(s.error_count, 30);
        assert_eq!(s.errors.len(), MAX_ERRORS);

        record_at(
            "test-source-a",
            &Err(AppError::Message("disk gone".into())),
            300,
        );
        let s = snapshot()["test-source-a"].clone();
        assert_eq!(s.errors, vec!["disk gone".to_string()]);
        assert_eq!(s.last_success_at, Some(100));
    }
}

//! Activity center (FEAT-15): persists background events so the UI can show
//! them in a notification drawer instead of transient toasts.
//!
//! Recording never fails the caller: errors are logged and swallowed.

use serde_json::Value;

use crate::database::Database;

/// Event types shown in the activity drawer. The UI renders a localized
/// message from `kind` + payload (`activity.kinds.<kind>` i18n keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    FailoverSwitched,
    BreakerOpened,
    LimitReached,
    SyncDone,
    SyncFailed,
    MigrationDone,
    ImportDone,
}

impl ActivityKind {
    #[cfg(test)]
    pub const ALL: [ActivityKind; 7] = [
        ActivityKind::FailoverSwitched,
        ActivityKind::BreakerOpened,
        ActivityKind::LimitReached,
        ActivityKind::SyncDone,
        ActivityKind::SyncFailed,
        ActivityKind::MigrationDone,
        ActivityKind::ImportDone,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ActivityKind::FailoverSwitched => "failover_switched",
            ActivityKind::BreakerOpened => "breaker_opened",
            ActivityKind::LimitReached => "limit_reached",
            ActivityKind::SyncDone => "sync_done",
            ActivityKind::SyncFailed => "sync_failed",
            ActivityKind::MigrationDone => "migration_done",
            ActivityKind::ImportDone => "import_done",
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Persist an event and notify the UI (debounced `activity-recorded`).
pub fn record(db: &Database, kind: ActivityKind, app: Option<&str>, payload: Value) {
    match db.insert_activity(kind.as_str(), app, &payload, now_ms()) {
        Ok(_) => crate::usage_events::notify_activity_recorded(),
        Err(e) => log::warn!("[activity] failed to record {}: {e}", kind.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kinds_are_unique_snake_case() {
        let mut names: Vec<_> = ActivityKind::ALL.iter().map(|k| k.as_str()).collect();
        assert!(names
            .iter()
            .all(|n| n.chars().all(|c| c.is_ascii_lowercase() || c == '_')));
        names.sort();
        names.dedup();
        assert_eq!(names.len(), ActivityKind::ALL.len());
    }

    #[test]
    fn record_persists_event() {
        let db = Database::memory().unwrap();
        record(
            &db,
            ActivityKind::BreakerOpened,
            Some("codex"),
            json!({"providerId": "p1"}),
        );
        let list = db.list_activity(10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, "breaker_opened");
        assert_eq!(list[0].app.as_deref(), Some("codex"));
        assert!(!list[0].read);
    }
}

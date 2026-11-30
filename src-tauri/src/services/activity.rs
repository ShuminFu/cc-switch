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

/// Persist an event, notify the UI (debounced `activity-recorded`) and raise
/// an OS notification when the user enabled one for this kind.
pub fn record(db: &Database, kind: ActivityKind, app: Option<&str>, payload: Value) {
    match db.insert_activity(kind.as_str(), app, &payload, now_ms()) {
        Ok(_) => crate::usage_events::notify_activity_recorded(),
        Err(e) => log::warn!("[activity] failed to record {}: {e}", kind.as_str()),
    }
    let settings = crate::settings::get_settings();
    if wants_os_notification(settings.activity_notifications.as_deref(), kind) {
        let lang = settings.language.as_deref().unwrap_or("en");
        let (title, body) = os_notification_text(lang, kind, app, &payload);
        crate::usage_events::show_os_notification(&title, &body);
    }
}

/// Whether `kind` is enabled in the user's OS-notification list (FEAT-15).
pub fn wants_os_notification(enabled: Option<&[String]>, kind: ActivityKind) -> bool {
    enabled.is_some_and(|kinds| kinds.iter().any(|k| k == kind.as_str()))
}

fn field<'a>(payload: &'a Value, key: &str) -> &'a str {
    payload.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Title and body of the OS notification for an activity event.
pub fn os_notification_text(
    lang: &str,
    kind: ActivityKind,
    app: Option<&str>,
    payload: &Value,
) -> (String, String) {
    let app = app.unwrap_or("");
    let provider = {
        let name = field(payload, "providerName");
        if name.is_empty() {
            field(payload, "providerId")
        } else {
            name
        }
    };
    let service = field(payload, "service");
    let error = field(payload, "error");
    let from = payload
        .get("from")
        .map(|v| v.to_string())
        .unwrap_or_default();
    let to = payload.get("to").map(|v| v.to_string()).unwrap_or_default();
    let zh = lang.starts_with("zh");
    let ja = lang.starts_with("ja");
    let de = lang.starts_with("de");
    let body = match kind {
        ActivityKind::FailoverSwitched if zh => format!("{app}：已故障转移到 {provider}"),
        ActivityKind::FailoverSwitched if ja => {
            format!("{app}: {provider} にフェイルオーバーしました")
        }
        ActivityKind::FailoverSwitched if de => {
            format!("{app}: Failover auf {provider} umgeschaltet")
        }
        ActivityKind::FailoverSwitched => format!("{app}: failover switched to {provider}"),
        ActivityKind::BreakerOpened if zh => format!("{app}：{provider} 的熔断器已打开"),
        ActivityKind::BreakerOpened if ja => {
            format!("{app}: {provider} のサーキットブレーカーが作動しました")
        }
        ActivityKind::BreakerOpened if de => {
            format!("{app}: Schutzschalter für {provider} ausgelöst")
        }
        ActivityKind::BreakerOpened => format!("{app}: circuit breaker opened for {provider}"),
        ActivityKind::LimitReached if zh => format!("{app}：{provider} 已达到消费限额"),
        ActivityKind::LimitReached if ja => format!("{app}: {provider} が利用上限に達しました"),
        ActivityKind::LimitReached if de => {
            format!("{app}: {provider} hat sein Ausgabenlimit erreicht")
        }
        ActivityKind::LimitReached => format!("{app}: {provider} reached its spending limit"),
        ActivityKind::SyncDone if zh => format!("{service} 同步已恢复"),
        ActivityKind::SyncDone if ja => format!("{service} 同期が復旧しました"),
        ActivityKind::SyncDone if de => format!("{service}-Synchronisierung funktioniert wieder"),
        ActivityKind::SyncDone => format!("{service} sync succeeded again"),
        ActivityKind::SyncFailed if zh => format!("{service} 同步失败：{error}"),
        ActivityKind::SyncFailed if ja => format!("{service} 同期に失敗しました: {error}"),
        ActivityKind::SyncFailed if de => {
            format!("{service}-Synchronisierung fehlgeschlagen: {error}")
        }
        ActivityKind::SyncFailed => format!("{service} sync failed: {error}"),
        ActivityKind::MigrationDone if zh => format!("数据库已从 v{from} 升级到 v{to}"),
        ActivityKind::MigrationDone if ja => {
            format!("データベースを v{from} から v{to} にアップグレードしました")
        }
        ActivityKind::MigrationDone if de => {
            format!("Datenbank von v{from} auf v{to} aktualisiert")
        }
        ActivityKind::MigrationDone => format!("Database upgraded from v{from} to v{to}"),
        ActivityKind::ImportDone if zh => "配置已导入".to_string(),
        ActivityKind::ImportDone if ja => "設定をインポートしました".to_string(),
        ActivityKind::ImportDone if de => "Konfiguration importiert".to_string(),
        ActivityKind::ImportDone => "Configuration imported".to_string(),
    };
    ("CC Switch".to_string(), body)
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
    fn os_notifications_follow_the_per_kind_setting() {
        let enabled = vec!["breaker_opened".to_string()];
        assert!(wants_os_notification(
            Some(&enabled),
            ActivityKind::BreakerOpened
        ));
        assert!(!wants_os_notification(
            Some(&enabled),
            ActivityKind::SyncDone
        ));
        assert!(!wants_os_notification(None, ActivityKind::BreakerOpened));
    }

    #[test]
    fn os_notification_text_is_localized_for_every_kind() {
        let payload =
            json!({"providerName": "Backup", "service": "S3", "error": "x", "from": 15, "to": 16});
        for kind in ActivityKind::ALL {
            for lang in ["en", "zh", "zh-TW", "ja", "de"] {
                let (title, body) = os_notification_text(lang, kind, Some("claude"), &payload);
                assert_eq!(title, "CC Switch");
                assert!(!body.trim().is_empty(), "{kind:?}/{lang}");
            }
        }
        let (_, body) = os_notification_text(
            "de",
            ActivityKind::FailoverSwitched,
            Some("codex"),
            &payload,
        );
        assert_eq!(body, "codex: Failover auf Backup umgeschaltet");
        let (_, body) = os_notification_text("en", ActivityKind::MigrationDone, None, &payload);
        assert_eq!(body, "Database upgraded from v15 to v16");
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

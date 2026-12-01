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
    /// CO-01: a budget crossed one of its thresholds.
    BudgetThreshold,
    /// CO-07: a usage webhook could not be delivered.
    WebhookFailed,
    /// CO-08: daily/weekly usage digest.
    UsageDigest,
    /// CO-09: spend/request/error-rate anomaly.
    UsageAnomaly,
    /// PX-10: a provider request/response hook failed.
    HookFailed,
    /// TS-02: changes from another device were applied.
    SyncRemoteApplied,
    /// TS-07: an API key was replaced across providers.
    KeyRotated,
    /// SR-06: a multi-file apply failed midway and was rolled back.
    ApplyRolledBack,
    /// PL-13: installed skills have newer versions in their repositories.
    SkillUpdatesAvailable,
    /// RT-08: an outbound prompt contained what looks like a secret.
    SecretDetected,
    /// CL-03: a team published a newer, correctly signed bundle.
    TeamBundleUpdate,
    /// CL-03: a team bundle failed its signature (or format) check.
    TeamBundleInvalid,
    /// MO-04: an action was run from the web dashboard.
    RemoteAction,
}

impl ActivityKind {
    #[cfg(test)]
    pub const ALL: [ActivityKind; 20] = [
        ActivityKind::FailoverSwitched,
        ActivityKind::BreakerOpened,
        ActivityKind::LimitReached,
        ActivityKind::SyncDone,
        ActivityKind::SyncFailed,
        ActivityKind::MigrationDone,
        ActivityKind::ImportDone,
        ActivityKind::BudgetThreshold,
        ActivityKind::WebhookFailed,
        ActivityKind::UsageDigest,
        ActivityKind::UsageAnomaly,
        ActivityKind::HookFailed,
        ActivityKind::SyncRemoteApplied,
        ActivityKind::KeyRotated,
        ActivityKind::ApplyRolledBack,
        ActivityKind::SkillUpdatesAvailable,
        ActivityKind::SecretDetected,
        ActivityKind::TeamBundleUpdate,
        ActivityKind::TeamBundleInvalid,
        ActivityKind::RemoteAction,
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
            ActivityKind::BudgetThreshold => "budget_threshold",
            ActivityKind::WebhookFailed => "webhook_failed",
            ActivityKind::UsageDigest => "usage_digest",
            ActivityKind::UsageAnomaly => "usage_anomaly",
            ActivityKind::HookFailed => "hook_failed",
            ActivityKind::SyncRemoteApplied => "sync_remote_applied",
            ActivityKind::KeyRotated => "key_rotated",
            ActivityKind::ApplyRolledBack => "apply_rolled_back",
            ActivityKind::SkillUpdatesAvailable => "skill_updates_available",
            ActivityKind::SecretDetected => "secret_detected",
            ActivityKind::TeamBundleUpdate => "team_bundle_update",
            ActivityKind::TeamBundleInvalid => "team_bundle_invalid",
            ActivityKind::RemoteAction => "remote_action",
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Persist an event, notify the UI (debounced `activity-recorded`) and raise
/// an OS notification when the user enabled one for this kind.
pub fn record(db: &Database, kind: ActivityKind, app: Option<&str>, payload: Value) {
    // EX-05: budget events for local API subscribers.
    let api_event = match kind {
        ActivityKind::BudgetThreshold => Some("budget-threshold"),
        ActivityKind::LimitReached => Some("limit-reached"),
        _ => None,
    };
    if let Some(name) = api_event {
        let mut data = payload.clone();
        if let Some(obj) = data.as_object_mut() {
            obj.entry("app").or_insert_with(|| serde_json::json!(app));
        }
        crate::local_api::events::publish(name, data);
    }
    match db.insert_activity(kind.as_str(), app, &payload, now_ms()) {
        Ok(_) => crate::usage_events::notify_activity_recorded(),
        Err(e) => log::warn!("[activity] failed to record {}: {e}", kind.as_str()),
    }
    let settings = crate::settings::get_settings();
    if wants_os_notification(settings.activity_notifications.as_deref(), kind)
        && !in_quiet_hours(
            settings.notification_quiet_hours.as_ref(),
            chrono::Local::now().naive_local().time(),
        )
    {
        let lang = settings.language.as_deref().unwrap_or("en");
        let (title, body) = os_notification_text(lang, kind, app, &payload);
        crate::usage_events::show_os_notification(&title, &body);
    }
    // CO-07: forward to the usage webhook (never for its own failures).
    if kind != ActivityKind::WebhookFailed {
        crate::services::usage_controls::webhook::on_activity(db, kind, app, &payload);
    }
}

/// Whether `time` falls inside the user's quiet hours (CO-08). The window
/// may wrap midnight (22 → 7); equal start and end means "never quiet".
pub fn in_quiet_hours(
    quiet: Option<&crate::settings::QuietHours>,
    time: chrono::NaiveTime,
) -> bool {
    use chrono::Timelike;
    let Some(q) = quiet.filter(|q| q.enabled) else {
        return false;
    };
    let (start, end, hour) = (q.start_hour % 24, q.end_hour % 24, time.hour() as u8);
    match start.cmp(&end) {
        std::cmp::Ordering::Equal => false,
        std::cmp::Ordering::Less => hour >= start && hour < end,
        std::cmp::Ordering::Greater => hour >= start || hour < end,
    }
}

/// Whether `kind` is enabled in the user's OS-notification list (FEAT-15).
pub fn wants_os_notification(enabled: Option<&[String]>, kind: ActivityKind) -> bool {
    enabled.is_some_and(|kinds| kinds.iter().any(|k| k == kind.as_str()))
}

/// Title and body of the OS notification for an activity event, in the
/// UI language (all nine; unknown codes use English).
pub fn os_notification_text(
    lang: &str,
    kind: ActivityKind,
    app: Option<&str>,
    payload: &Value,
) -> (String, String) {
    let body = crate::services::activity_text::notification_body(lang, kind, app, payload);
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
            for lang in ["en", "zh", "zh-TW", "ja", "de", "fr", "es", "ko", "pt-BR"] {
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
    fn quiet_hours_wrap_midnight() {
        use crate::settings::QuietHours;
        let t = |h| chrono::NaiveTime::from_hms_opt(h, 30, 0).unwrap();
        let night = QuietHours {
            enabled: true,
            start_hour: 22,
            end_hour: 7,
        };
        assert!(in_quiet_hours(Some(&night), t(23)));
        assert!(in_quiet_hours(Some(&night), t(3)));
        assert!(!in_quiet_hours(Some(&night), t(7)));
        assert!(!in_quiet_hours(Some(&night), t(12)));
        let day = QuietHours {
            enabled: true,
            start_hour: 9,
            end_hour: 17,
        };
        assert!(in_quiet_hours(Some(&day), t(9)));
        assert!(!in_quiet_hours(Some(&day), t(17)));
        let off = QuietHours {
            enabled: false,
            ..night
        };
        assert!(!in_quiet_hours(Some(&off), t(23)));
        assert!(!in_quiet_hours(None, t(23)));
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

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
}

impl ActivityKind {
    #[cfg(test)]
    pub const ALL: [ActivityKind; 15] = [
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
        ActivityKind::BudgetThreshold => {
            let name = field(payload, "budgetName");
            let pct = payload
                .get("threshold")
                .map(|v| v.to_string())
                .unwrap_or_default();
            let spent = field(payload, "spentUsd");
            let amount = field(payload, "amountUsd");
            if zh {
                format!("预算「{name}」已用 {pct}%（${spent} / ${amount}）")
            } else if ja {
                format!("予算「{name}」が {pct}% に達しました（${spent} / ${amount}）")
            } else if de {
                format!("Budget „{name}“ hat {pct}% erreicht (${spent} / ${amount})")
            } else {
                format!("Budget \"{name}\" reached {pct}% (${spent} / ${amount})")
            }
        }
        ActivityKind::WebhookFailed if zh => format!("用量 Webhook 发送失败：{error}"),
        ActivityKind::WebhookFailed if ja => {
            format!("使用量 Webhook の送信に失敗しました: {error}")
        }
        ActivityKind::WebhookFailed if de => {
            format!("Nutzungs-Webhook konnte nicht zugestellt werden: {error}")
        }
        ActivityKind::WebhookFailed => format!("Usage webhook delivery failed: {error}"),
        ActivityKind::UsageDigest => {
            let cost = field(payload, "totalCostUsd");
            let model = field(payload, "topModel");
            let weekly = field(payload, "frequency") == "weekly";
            match (zh, ja, de, weekly) {
                (true, _, _, false) => format!("昨日花费 ${cost}，最常用模型 {model}"),
                (true, _, _, true) => format!("上周花费 ${cost}，最常用模型 {model}"),
                (_, true, _, false) => format!("昨日の利用額 ${cost}、最多モデル {model}"),
                (_, true, _, true) => format!("先週の利用額 ${cost}、最多モデル {model}"),
                (_, _, true, false) => format!("Gestern ausgegeben: ${cost}, Top-Modell {model}"),
                (_, _, true, true) => {
                    format!("Letzte Woche ausgegeben: ${cost}, Top-Modell {model}")
                }
                (_, _, _, false) => format!("Yesterday's spend: ${cost}, top model {model}"),
                (_, _, _, true) => format!("Last week's spend: ${cost}, top model {model}"),
            }
        }
        ActivityKind::SyncRemoteApplied => {
            let n = payload
                .get("changes")
                .map(|v| v.to_string())
                .unwrap_or_default();
            if zh {
                format!("{service}：已应用来自其他设备的 {n} 项更改")
            } else if ja {
                format!("{service}: 他のデバイスからの変更 {n} 件を適用しました")
            } else if de {
                format!("{service}: {n} Änderungen von anderen Geräten übernommen")
            } else {
                format!("{service}: applied {n} changes from other devices")
            }
        }
        ActivityKind::ApplyRolledBack if zh => {
            format!("{app}：切换到 {provider} 时写入配置失败，已回滚所有文件：{error}")
        }
        ActivityKind::ApplyRolledBack if ja => format!(
            "{app}: {provider} への切り替え中に書き込みが失敗したため、すべてのファイルを元に戻しました: {error}"
        ),
        ActivityKind::ApplyRolledBack if de => format!(
            "{app}: Schreiben beim Wechsel zu {provider} fehlgeschlagen, alle Dateien wurden zurückgesetzt: {error}"
        ),
        ActivityKind::ApplyRolledBack => format!(
            "{app}: writing the config for {provider} failed; all files were rolled back: {error}"
        ),
        ActivityKind::KeyRotated => {
            let n = payload
                .get("providers")
                .map(|v| v.to_string())
                .unwrap_or_default();
            if zh {
                format!("已在 {n} 个供应商中轮换 API 密钥")
            } else if ja {
                format!("{n} 件のプロバイダーで API キーをローテーションしました")
            } else if de {
                format!("API-Schlüssel in {n} Anbietern rotiert")
            } else {
                format!("API key rotated in {n} providers")
            }
        }
        ActivityKind::UsageAnomaly => {
            let metric = field(payload, "metric");
            if zh {
                format!("{app}：检测到异常（{metric}）")
            } else if ja {
                format!("{app}: 異常を検出しました（{metric}）")
            } else if de {
                format!("{app}: Auffälligkeit erkannt ({metric})")
            } else {
                format!("{app}: unusual {metric} detected")
            }
        }
        ActivityKind::HookFailed if zh => format!("{app}：{provider} 的请求钩子失败：{error}"),
        ActivityKind::HookFailed if ja => {
            format!("{app}: {provider} のリクエストフックが失敗しました: {error}")
        }
        ActivityKind::HookFailed if de => {
            format!("{app}: Request-Hook von {provider} fehlgeschlagen: {error}")
        }
        ActivityKind::HookFailed => format!("{app}: request hook of {provider} failed: {error}"),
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

//! Auto-sync worker shared by every sync backend (CCS-609).
//!
//! Each backend gets its own worker, change channel and suppression depth
//! (see [`AutoSyncState`]): a database change that touches a synced table
//! schedules a debounced upload on every backend whose settings have
//! auto-sync enabled.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{channel, Receiver, Sender};

use crate::error::AppError;
use crate::services::sync_backend::{self, AutoSyncState, S3Backend, SyncBackend, WebDavBackend};
use crate::settings::WebDavSyncStatus;

const AUTO_SYNC_DEBOUNCE_MS: u64 = 1000;
pub(crate) const MAX_AUTO_SYNC_WAIT_MS: u64 = 10_000;

/// Pauses the auto upload of backend `B` while alive (manual download or
/// snapshot restore: the applied data must not be re-uploaded right away).
pub(crate) struct AutoSyncSuppressionGuard {
    state: &'static AutoSyncState,
}

impl AutoSyncSuppressionGuard {
    pub fn new<B: SyncBackend>() -> Self {
        let state = B::auto_sync_state();
        state.suppress_depth.fetch_add(1, Ordering::SeqCst);
        Self { state }
    }
}

impl Drop for AutoSyncSuppressionGuard {
    fn drop(&mut self) {
        let _ =
            self.state
                .suppress_depth
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                    Some(value.saturating_sub(1))
                });
    }
}

pub(crate) fn is_auto_sync_suppressed<B: SyncBackend>() -> bool {
    B::auto_sync_state().suppress_depth.load(Ordering::SeqCst) > 0
}

/// Whether a change to `table` schedules an upload (CCS-1019): every table
/// classified as synced in [`TABLE_SYNC_CLASSES`], except the row metadata
/// that the synced tables' triggers maintain alongside them. Tables missing
/// from the classification (e.g. created by a newer client) do not trigger.
///
/// [`TABLE_SYNC_CLASSES`]: crate::database::sync_tables::TABLE_SYNC_CLASSES
pub fn should_trigger_for_table(table: &str) -> bool {
    use crate::database::sync_tables::{SyncClass, TABLE_SYNC_CLASSES};
    let normalized = table.trim().to_ascii_lowercase();
    normalized != crate::database::sync_merge::ROW_META_TABLE
        && TABLE_SYNC_CLASSES
            .iter()
            .any(|(name, class)| *name == normalized && *class == SyncClass::Synced)
}

pub(crate) fn enqueue_change_signal(tx: &Sender<String>, table: &str) -> bool {
    match tx.try_send(table.to_string()) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) | Err(TrySendError::Closed(_)) => false,
    }
}

pub(crate) fn auto_sync_wait_duration(started_at: Instant, now: Instant) -> Option<Duration> {
    let max_wait = Duration::from_millis(MAX_AUTO_SYNC_WAIT_MS);
    let debounce = Duration::from_millis(AUTO_SYNC_DEBOUNCE_MS);
    let elapsed = now.saturating_duration_since(started_at);
    if elapsed >= max_wait {
        return None;
    }
    Some(debounce.min(max_wait - elapsed))
}

/// Whether the settings allow an auto upload. A detected conflict pauses
/// auto-sync until the user resolves it (manual download, or a confirmed
/// forced upload, clears the status).
pub(crate) fn should_run_auto_sync<B: SyncBackend>(settings: Option<&B::Settings>) -> bool {
    let Some(sync) = settings else {
        return false;
    };
    B::enabled(sync) && B::auto_sync(sync) && status_source(B::status(sync)) != Some("conflict")
}

fn status_source(status: &WebDavSyncStatus) -> Option<&str> {
    status.last_error_source.as_deref()
}

fn emit_auto_sync_status_updated<B: SyncBackend>(
    app: &AppHandle,
    status: &str,
    error: Option<&str>,
) {
    let payload = match error {
        Some(message) => json!({
            "source": "auto",
            "status": status,
            "error": message,
        }),
        None => json!({
            "source": "auto",
            "status": status,
        }),
    };

    if let Err(err) = app.emit(B::STATUS_EVENT, payload) {
        log::debug!(
            "[{}] failed to emit sync status update event: {err}",
            B::LABEL
        );
    }
}

/// Event telling the UI that another device's rows were merged into the
/// database (CCS-1018): every query is stale.
pub const EVENT_SYNC_REMOTE_MERGED: &str = "sync-remote-merged";

/// Emits [`EVENT_SYNC_REMOTE_MERGED`] (no-op without a running app).
pub(crate) fn emit_remote_merged() {
    #[cfg(test)]
    observed::record(EVENT_SYNC_REMOTE_MERGED);
    if let Some(handle) = crate::ui_events::app_handle() {
        if let Err(err) = handle.emit(EVENT_SYNC_REMOTE_MERGED, ()) {
            log::debug!("failed to emit {EVENT_SYNC_REMOTE_MERGED}: {err}");
        }
    }
}

/// Whether an upload merged another device's rows into the database first
/// (CCS-1018).
pub(crate) fn upload_merged_remote(result: &serde_json::Value) -> bool {
    result
        .get("mergedRemote")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

/// CCS-1018: after an upload merged another device's rows, the live files
/// follow the database and the UI refreshes. The caller holds every app's
/// switch lock (CCS-1017).
pub(crate) async fn resync_after_merge(state: &crate::store::AppState) -> Result<(), AppError> {
    let state = state.shared_handle();
    let result = tauri::async_runtime::spawn_blocking(move || {
        crate::services::provider::ProviderService::sync_current_to_live_locked(
            &state,
            &crate::services::provider::SwitchContext::new(
                crate::services::switch_history::SwitchSource::SyncApply,
            ),
        )?;
        crate::settings::reload_settings()
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))
    .and_then(|r| r);
    emit_remote_merged();
    result
}

async fn run_auto_sync_upload<B: SyncBackend>(
    db: &crate::database::Database,
    app: &AppHandle,
) -> Result<(), AppError> {
    let settings = B::load_settings();
    if !should_run_auto_sync::<B>(settings.as_ref()) {
        return Ok(());
    }
    let Some(mut sync_settings) = settings else {
        return Ok(());
    };

    // CCS-1017/1018: an upload may merge another device's rows; switches
    // wait until the merge and the live re-sync after it are done.
    let state = app.try_state::<crate::store::AppState>();
    let _switch_guards = match state.as_ref() {
        Some(state) => crate::services::provider::lock_all_switches(&state.proxy_service).await,
        None => Vec::new(),
    };
    let result =
        sync_backend::run_with_sync_lock(B::upload(db, &mut sync_settings, false, false)).await;
    match result {
        Ok(value) => {
            if let Some(state) = state.as_ref() {
                if upload_merged_remote(&value) {
                    if let Err(err) = resync_after_merge(state.inner()).await {
                        log::warn!("[{}] live sync after a merge failed: {err}", B::LABEL);
                    }
                }
            }
            emit_auto_sync_status_updated::<B>(app, "success", None);
            Ok(())
        }
        Err(err) => {
            sync_backend::persist_sync_error::<B>(&mut sync_settings, &err, "auto");
            emit_auto_sync_status_updated::<B>(app, "error", Some(&err.to_string()));
            Err(err)
        }
    }
}

fn notify_backend<B: SyncBackend>(table: &str) {
    if is_auto_sync_suppressed::<B>() {
        return;
    }
    let Some(tx) = B::auto_sync_state().change_tx.get() else {
        return;
    };
    let _ = enqueue_change_signal(tx, table);
}

/// Database update hook: schedule an auto upload on every backend.
pub fn notify_db_changed(table: &str) {
    if !should_trigger_for_table(table) {
        return;
    }
    #[cfg(test)]
    observed::record(table);
    notify_backend::<WebDavBackend>(table);
    notify_backend::<S3Backend>(table);
}

/// Start the auto-sync worker of every backend (idempotent).
pub fn start_workers(db: Arc<crate::database::Database>, app: AppHandle) {
    start_worker::<WebDavBackend>(db.clone(), app.clone());
    start_worker::<S3Backend>(db, app);
}

fn start_worker<B: SyncBackend>(db: Arc<crate::database::Database>, app: AppHandle) {
    let state = B::auto_sync_state();
    if state.change_tx.get().is_some() {
        return;
    }

    // Buffer size 1 is enough: we only need "dirty" signals, not every event.
    let (tx, rx) = channel::<String>(1);
    if state.change_tx.set(tx).is_err() {
        return;
    }

    tauri::async_runtime::spawn(async move {
        run_worker_loop::<B>(db, rx, app).await;
    });
}

async fn run_worker_loop<B: SyncBackend>(
    db: Arc<crate::database::Database>,
    mut rx: Receiver<String>,
    app: AppHandle,
) {
    while let Some(first_table) = rx.recv().await {
        let started_at = Instant::now();
        let mut merged_count = 1usize;

        while let Some(wait_for) = auto_sync_wait_duration(started_at, Instant::now()) {
            let timeout = tokio::time::timeout(wait_for, rx.recv()).await;

            match timeout {
                Ok(Some(_)) => merged_count += 1,
                Ok(None) => return,
                Err(_) => break,
            }
        }

        log::debug!(
            "[{}][AutoSync] Triggered by table={first_table}, merged_changes={merged_count}",
            B::LABEL
        );

        if let Err(err) = run_auto_sync_upload::<B>(&db, &app).await {
            log::warn!("[{}][AutoSync] Upload failed: {err}", B::LABEL);
        }
    }
}

/// Tables that scheduled an upload on the current thread (tests only: the
/// update hook runs synchronously on the writing thread).
#[cfg(test)]
pub(crate) mod observed {
    use std::cell::RefCell;

    thread_local! {
        static TABLES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) fn record(table: &str) {
        TABLES.with(|t| t.borrow_mut().push(table.to_string()));
    }

    /// Returns and clears the tables recorded on this thread.
    pub(crate) fn take() -> Vec<String> {
        TABLES.with(|t| std::mem::take(&mut *t.borrow_mut()))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        auto_sync_wait_duration, enqueue_change_signal, is_auto_sync_suppressed,
        should_run_auto_sync, should_trigger_for_table, AutoSyncSuppressionGuard,
        MAX_AUTO_SYNC_WAIT_MS,
    };
    use crate::services::sync_backend::{S3Backend, SyncBackend, WebDavBackend};
    use crate::settings::{S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};
    use std::time::{Duration, Instant};
    use tokio::sync::mpsc::channel;

    #[test]
    fn should_trigger_sync_for_config_tables_only() {
        assert!(should_trigger_for_table("providers"));
        assert!(should_trigger_for_table("settings"));
        assert!(!should_trigger_for_table("proxy_request_logs"));
        assert!(!should_trigger_for_table("provider_health"));
        assert!(!should_trigger_for_table("sync_row_meta"));
        assert!(!should_trigger_for_table("some_future_table"));
    }

    /// CCS-1019: the trigger list follows the sync classification.
    #[test]
    fn every_synced_table_triggers_an_upload() {
        use crate::database::sync_tables::{SyncClass, TABLE_SYNC_CLASSES};
        for (table, class) in TABLE_SYNC_CLASSES {
            let expected = *class == SyncClass::Synced && *table != "sync_row_meta";
            assert_eq!(should_trigger_for_table(table), expected, "{table}");
        }
        assert!(should_trigger_for_table("profiles"));
        assert!(should_trigger_for_table("model_pricing"));
    }

    #[test]
    fn saving_a_profile_schedules_an_upload() {
        let db = crate::database::Database::memory().unwrap();
        super::observed::take();
        db.save_profile(&crate::database::Profile {
            id: "p1".into(),
            name: "Work".into(),
            payload: "{}".into(),
            sort_order: None,
            created_at: Some(1),
            updated_at: Some(1),
        })
        .unwrap();
        assert!(super::observed::take().contains(&"profiles".to_string()));
    }

    #[test]
    fn max_wait_caps_flush_latency_for_continuous_events() {
        let started = Instant::now();
        let later = started + Duration::from_millis(MAX_AUTO_SYNC_WAIT_MS + 1);
        assert!(auto_sync_wait_duration(started, later).is_none());
    }

    #[tokio::test]
    async fn enqueue_change_signal_drops_when_channel_is_full() {
        let (tx, _rx) = channel::<String>(1);
        assert!(enqueue_change_signal(&tx, "providers"));
        assert!(!enqueue_change_signal(&tx, "providers"));
    }

    #[test]
    fn service_layer_does_not_depend_on_commands_layer() {
        let needle = ["crate", "commands", ""].join("::");
        for source in [
            include_str!("sync_auto.rs"),
            include_str!("sync_backend.rs"),
        ] {
            assert!(
                !source.contains(&needle),
                "services layer should not depend on commands layer"
            );
        }
    }

    /// Builds settings of backend `B` with the given flags.
    trait AutoSyncFixture: SyncBackend {
        fn with_flags(enabled: bool, auto_sync: bool, status: WebDavSyncStatus) -> Self::Settings;
    }

    impl AutoSyncFixture for WebDavBackend {
        fn with_flags(enabled: bool, auto_sync: bool, status: WebDavSyncStatus) -> Self::Settings {
            WebDavSyncSettings {
                enabled,
                auto_sync,
                status,
                ..WebDavSyncSettings::default()
            }
        }
    }

    impl AutoSyncFixture for S3Backend {
        fn with_flags(enabled: bool, auto_sync: bool, status: WebDavSyncStatus) -> Self::Settings {
            S3SyncSettings {
                enabled,
                auto_sync,
                status,
                ..S3SyncSettings::default()
            }
        }
    }

    fn should_run_auto_sync_requires_enabled_and_auto_sync_flag<B: AutoSyncFixture>() {
        assert!(!should_run_auto_sync::<B>(None));
        let ok = WebDavSyncStatus::default();
        assert!(!should_run_auto_sync::<B>(Some(&B::with_flags(
            false,
            true,
            ok.clone()
        ))));
        assert!(!should_run_auto_sync::<B>(Some(&B::with_flags(
            true,
            false,
            ok.clone()
        ))));
        assert!(should_run_auto_sync::<B>(Some(&B::with_flags(
            true, true, ok
        ))));
    }

    fn conflict_pauses_auto_sync<B: AutoSyncFixture>() {
        let conflict = WebDavSyncStatus {
            last_error_source: Some("conflict".to_string()),
            ..WebDavSyncStatus::default()
        };
        assert!(!should_run_auto_sync::<B>(Some(&B::with_flags(
            true, true, conflict
        ))));
        let auto_error = WebDavSyncStatus {
            last_error_source: Some("auto".to_string()),
            ..WebDavSyncStatus::default()
        };
        assert!(should_run_auto_sync::<B>(Some(&B::with_flags(
            true, true, auto_error
        ))));
    }

    fn suppression_guard_enables_and_restores_state<B: SyncBackend>() {
        assert!(!is_auto_sync_suppressed::<B>());
        {
            let _guard = AutoSyncSuppressionGuard::new::<B>();
            assert!(is_auto_sync_suppressed::<B>());
            {
                let _nested = AutoSyncSuppressionGuard::new::<B>();
                assert!(is_auto_sync_suppressed::<B>());
            }
            assert!(is_auto_sync_suppressed::<B>());
        }
        assert!(!is_auto_sync_suppressed::<B>());
    }

    /// The same suite for every backend (CCS-609).
    macro_rules! auto_sync_suite {
        ($module:ident, $backend:ty) => {
            mod $module {
                use super::*;

                #[test]
                fn should_run_auto_sync_requires_enabled_and_auto_sync_flag() {
                    super::should_run_auto_sync_requires_enabled_and_auto_sync_flag::<$backend>();
                }

                #[test]
                fn conflict_pauses_auto_sync() {
                    super::conflict_pauses_auto_sync::<$backend>();
                }

                #[test]
                #[serial_test::serial(auto_sync_suppression)]
                fn suppression_guard_enables_and_restores_state() {
                    super::suppression_guard_enables_and_restores_state::<$backend>();
                }
            }
        };
    }

    auto_sync_suite!(webdav, WebDavBackend);
    auto_sync_suite!(s3, S3Backend);

    #[test]
    #[serial_test::serial(auto_sync_suppression)]
    fn suppression_is_per_backend() {
        let _guard = AutoSyncSuppressionGuard::new::<WebDavBackend>();
        assert!(is_auto_sync_suppressed::<WebDavBackend>());
        assert!(!is_auto_sync_suppressed::<S3Backend>());
    }
}

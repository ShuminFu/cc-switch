use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{channel, Receiver, Sender};

use crate::error::AppError;
use crate::services::webdav_sync as webdav_sync_service;
use crate::settings::{self, WebDavSyncSettings};

const AUTO_SYNC_DEBOUNCE_MS: u64 = 1000;
pub(crate) const MAX_AUTO_SYNC_WAIT_MS: u64 = 10_000;

static DB_CHANGE_TX: OnceLock<Sender<String>> = OnceLock::new();
static AUTO_SYNC_SUPPRESS_DEPTH: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct AutoSyncSuppressionGuard;

impl AutoSyncSuppressionGuard {
    pub fn new() -> Self {
        AUTO_SYNC_SUPPRESS_DEPTH.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for AutoSyncSuppressionGuard {
    fn drop(&mut self) {
        let _ =
            AUTO_SYNC_SUPPRESS_DEPTH.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                Some(value.saturating_sub(1))
            });
        if !is_auto_sync_suppressed() {
            // 抑制期间到达的用户修改不丢弃，抑制结束后补发（SYNC-09）
            replay_deferred_signal();
            crate::services::s3_auto_sync::replay_deferred_signal();
        }
    }
}

pub(crate) fn is_auto_sync_suppressed() -> bool {
    AUTO_SYNC_SUPPRESS_DEPTH.load(Ordering::SeqCst) > 0
}

thread_local! {
    static OWN_SYNC_WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 在当前线程上执行同步流程自身的数据库写入（应用下载的快照、写同步状态等）。
/// 期间触发的变更信号会被忽略，而不是当成用户修改再上传一次（SYNC-09）。
///
/// SQLite 的 update hook 在执行写入的线程上同步回调，因此线程级标记足以区分来源；
/// `f` 必须是同步代码（不能跨 `.await`）。
pub(crate) fn as_sync_own_writes<T>(f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            OWN_SYNC_WRITES.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
    OWN_SYNC_WRITES.with(|c| c.set(c.get() + 1));
    let _reset = Reset;
    f()
}

pub(crate) fn is_sync_own_write() -> bool {
    OWN_SYNC_WRITES.with(|c| c.get() > 0)
}

/// 抑制期间收到的最后一个变更表名（只需要一次补发，具体表名仅用于日志）
static DEFERRED_SIGNAL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn replay_deferred_signal() {
    let deferred = DEFERRED_SIGNAL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let (Some(table), Some(tx)) = (deferred, DB_CHANGE_TX.get()) {
        log::debug!("[WebDAV] replaying change signal deferred during sync: {table}");
        let _ = enqueue_change_signal(tx, &table);
    }
}

pub fn should_trigger_for_table(table: &str) -> bool {
    let normalized = table.trim().to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "providers"
            | "provider_endpoints"
            | "mcp_servers"
            | "prompts"
            | "skills"
            | "skill_repos"
            | "settings"
            | "proxy_config"
    )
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

fn should_run_auto_sync(settings: Option<&WebDavSyncSettings>) -> bool {
    let Some(sync) = settings else {
        return false;
    };
    sync.enabled && sync.auto_sync
}

fn persist_auto_sync_error(settings: &mut WebDavSyncSettings, error: &AppError) {
    settings.status.last_error = Some(error.to_string());
    settings.status.last_error_source = Some("auto".to_string());
    let _ = settings::update_webdav_sync_status(settings.status.clone());
}

fn emit_auto_sync_status_updated(app: &AppHandle, status: &str, error: Option<&str>) {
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

    if let Err(err) = app.emit("webdav-sync-status-updated", payload) {
        log::debug!("[WebDAV] failed to emit sync status update event: {err}");
    }
}

async fn run_auto_sync_upload(
    db: &crate::database::Database,
    app: &AppHandle,
) -> Result<(), AppError> {
    let mut settings = settings::get_webdav_sync_settings();
    if !should_run_auto_sync(settings.as_ref()) {
        return Ok(());
    }

    let mut sync_settings = match settings.take() {
        Some(value) => value,
        None => return Ok(()),
    };

    // 本地没有任何供应商 / MCP 数据时不自动上传，避免空库覆盖远端（SYNC-03）；
    // 手动上传不受影响
    if !db.has_syncable_content()? {
        log::warn!("[WebDAV] 本地数据库为空，跳过自动上传以免覆盖远端数据");
        return Ok(());
    }

    let result = webdav_sync_service::run_with_sync_lock(
        webdav_sync_service::upload_with_conflict_check(db, &mut sync_settings, true),
    )
    .await;
    match result {
        Ok(_) => {
            emit_auto_sync_status_updated(app, "success", None);
            Ok(())
        }
        Err(err) => {
            persist_auto_sync_error(&mut sync_settings, &err);
            emit_auto_sync_status_updated(
                app,
                crate::services::sync_protocol::auto_sync_error_status(&err),
                Some(&err.to_string()),
            );
            Err(err)
        }
    }
}

pub fn notify_db_changed(table: &str) {
    if is_sync_own_write() || !should_trigger_for_table(table) {
        return;
    }
    if is_auto_sync_suppressed() {
        *DEFERRED_SIGNAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(table.to_string());
        // 抑制恰好在此刻结束：自己补发，避免信号落在 Drop 的补发之后而丢失
        if !is_auto_sync_suppressed() {
            replay_deferred_signal();
        }
        return;
    }
    let Some(tx) = DB_CHANGE_TX.get() else {
        return;
    };
    let _ = enqueue_change_signal(tx, table);
}

/// 自动上传失败后的重试间隔（SYNC-08）：30s、60s、120s… 指数增长，上限 30 分钟，
/// 叠加 ±20% 抖动，避免多台设备同时恢复网络后一起打到服务器。
pub(crate) fn auto_sync_retry_delay(failed_attempts: u32) -> Duration {
    const BASE_SECS: u64 = 30;
    const MAX_SECS: u64 = 30 * 60;
    let exp = failed_attempts.saturating_sub(1).min(16);
    let secs = BASE_SECS.saturating_mul(1u64 << exp).min(MAX_SECS);
    let jitter_span = secs / 5;
    let jitter = if jitter_span == 0 {
        0
    } else {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0);
        seed % (2 * jitter_span + 1)
    };
    Duration::from_secs((secs + jitter).saturating_sub(jitter_span).max(1))
}

pub fn start_worker(db: Arc<crate::database::Database>, app: tauri::AppHandle) {
    if DB_CHANGE_TX.get().is_some() {
        return;
    }

    // Buffer size 1 is enough: we only need "dirty" signals, not every event.
    let (tx, rx) = channel::<String>(1);
    if DB_CHANGE_TX.set(tx).is_err() {
        return;
    }

    tauri::async_runtime::spawn(async move {
        run_worker_loop(db, rx, app).await;
    });
}

async fn run_worker_loop(
    db: Arc<crate::database::Database>,
    mut rx: Receiver<String>,
    app: tauri::AppHandle,
) {
    // 上传失败后保持"脏"状态并按退避重试（SYNC-08）；新的变更信号会照常触发防抖上传。
    // 脏状态用标记文件跨重启保留：上次退出前没传上去的改动，启动后会重试
    let mut failed_attempts: u32 =
        u32::from(crate::services::sync_protocol::auto_sync_pending("webdav"));
    loop {
        let first_table = if failed_attempts > 0 {
            let delay = auto_sync_retry_delay(failed_attempts);
            tokio::select! {
                next = rx.recv() => match next {
                    Some(table) => table,
                    None => return,
                },
                _ = tokio::time::sleep(delay) => "retry".to_string(),
            }
        } else {
            match rx.recv().await {
                Some(table) => table,
                None => return,
            }
        };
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
            "[WebDAV][AutoSync] Triggered by table={first_table}, merged_changes={merged_count}"
        );

        match run_auto_sync_upload(&db, &app).await {
            Ok(()) => {
                failed_attempts = 0;
                crate::services::sync_protocol::set_auto_sync_pending("webdav", false);
            }
            Err(err) => {
                failed_attempts = failed_attempts.saturating_add(1);
                crate::services::sync_protocol::set_auto_sync_pending("webdav", true);
                log::warn!(
                    "[WebDAV][AutoSync] Upload failed (attempt {failed_attempts}), will retry: {err}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        auto_sync_wait_duration, enqueue_change_signal, is_auto_sync_suppressed,
        should_run_auto_sync, should_trigger_for_table, AutoSyncSuppressionGuard,
        MAX_AUTO_SYNC_WAIT_MS,
    };
    use crate::settings::WebDavSyncSettings;
    use std::time::{Duration, Instant};
    use tokio::sync::mpsc::channel;

    #[test]
    fn retry_delay_backs_off_with_jitter_and_caps() {
        use super::auto_sync_retry_delay;
        let first = auto_sync_retry_delay(1).as_secs();
        assert!((24..=36).contains(&first), "≈30s ±20%: {first}");
        let third = auto_sync_retry_delay(3).as_secs();
        assert!((96..=144).contains(&third), "≈120s ±20%: {third}");
        let capped = auto_sync_retry_delay(50).as_secs();
        assert!((24 * 60..=36 * 60).contains(&capped), "{capped}");
    }

    #[test]
    fn should_trigger_sync_for_config_tables_only() {
        assert!(should_trigger_for_table("providers"));
        assert!(should_trigger_for_table("settings"));
        assert!(!should_trigger_for_table("proxy_request_logs"));
        assert!(!should_trigger_for_table("provider_health"));
    }

    #[test]
    #[serial_test::serial(auto_sync_suppression)]
    fn suppression_guard_enables_and_restores_state() {
        assert!(!is_auto_sync_suppressed());
        {
            let _guard = AutoSyncSuppressionGuard::new();
            assert!(is_auto_sync_suppressed());
        }
        assert!(!is_auto_sync_suppressed());
    }

    fn deferred() -> Option<String> {
        super::DEFERRED_SIGNAL.lock().unwrap().clone()
    }

    #[test]
    #[serial_test::serial(auto_sync_suppression)]
    fn user_changes_during_suppression_are_deferred_not_dropped() {
        super::replay_deferred_signal();
        {
            let _guard = AutoSyncSuppressionGuard::new();
            // The download's own writes are ignored entirely…
            super::as_sync_own_writes(|| super::notify_db_changed("providers"));
            assert_eq!(deferred(), None);
            // …while a user edit on another thread is kept for later.
            std::thread::spawn(|| super::notify_db_changed("mcp_servers"))
                .join()
                .unwrap();
            assert_eq!(deferred().as_deref(), Some("mcp_servers"));
            // Irrelevant tables are still ignored.
            super::notify_db_changed("proxy_request_logs");
            assert_eq!(deferred().as_deref(), Some("mcp_servers"));
        }
        // Dropping the last guard replays (and clears) the deferred signal.
        assert_eq!(deferred(), None);
        assert!(!super::is_sync_own_write());
    }

    #[test]
    fn own_write_marker_is_scoped_and_nestable() {
        assert!(!super::is_sync_own_write());
        super::as_sync_own_writes(|| {
            super::as_sync_own_writes(|| assert!(super::is_sync_own_write()));
            assert!(super::is_sync_own_write());
        });
        assert!(!super::is_sync_own_write());
        let other_thread = std::thread::spawn(super::is_sync_own_write);
        super::as_sync_own_writes(|| assert!(!other_thread.join().unwrap()));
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
    fn should_run_auto_sync_requires_enabled_and_auto_sync_flag() {
        assert!(!should_run_auto_sync(None));

        let disabled = WebDavSyncSettings {
            enabled: false,
            auto_sync: true,
            ..WebDavSyncSettings::default()
        };
        assert!(!should_run_auto_sync(Some(&disabled)));

        let auto_sync_off = WebDavSyncSettings {
            enabled: true,
            auto_sync: false,
            ..WebDavSyncSettings::default()
        };
        assert!(!should_run_auto_sync(Some(&auto_sync_off)));

        let enabled = WebDavSyncSettings {
            enabled: true,
            auto_sync: true,
            ..WebDavSyncSettings::default()
        };
        assert!(should_run_auto_sync(Some(&enabled)));
    }

    #[test]
    fn service_layer_does_not_depend_on_commands_layer() {
        let source = include_str!("webdav_auto_sync.rs");
        let needle = ["crate", "commands", ""].join("::");
        assert!(
            !source.contains(&needle),
            "services layer should not depend on commands layer"
        );
    }
}

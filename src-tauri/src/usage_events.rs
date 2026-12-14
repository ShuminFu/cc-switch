//! 使用统计实时刷新事件模块
//!
//! 当 `proxy_request_logs` 表写入新数据时（代理日志、会话同步、归档等），
//! 通过本模块向前端 emit `usage-log-recorded` 事件，让 UsageDashboard
//! 立刻 invalidate 查询缓存而无需等待轮询周期。
//!
//! 设计要点：
//! - 全局单例 AppHandle：写日志路径上不持有 AppHandle，用 OnceCell 共享。
//! - 尾随节流（CCS-139）：首个通知开启一个 1s 窗口，窗口结束时 emit 一次；
//!   窗口内的其余通知合并进这一次。持续写入时事件间隔至少为一个窗口，
//!   避免看板在每 200ms 重新拉取全部统计查询。
//! - 不阻塞写入：通知失败仅记录 warn 日志，不向上传播错误。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

/// 前端监听的事件名
pub const EVENT_USAGE_LOG_RECORDED: &str = "usage-log-recorded";

/// Trailing throttle window: at most one event per window under sustained writes.
const THROTTLE_WINDOW: Duration = Duration::from_millis(1000);

static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

fn throttle() -> &'static TrailingThrottle {
    static THROTTLE: OnceLock<TrailingThrottle> = OnceLock::new();
    THROTTLE.get_or_init(|| TrailingThrottle::new(THROTTLE_WINDOW))
}

/// Coalesces notifications: the first one in an idle period schedules a single
/// emit after `window`; notifications until then are merged into it.
pub(crate) struct TrailingThrottle {
    window: Duration,
    scheduled: Arc<AtomicBool>,
}

impl TrailingThrottle {
    pub(crate) fn new(window: Duration) -> Self {
        Self {
            window,
            scheduled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Record a notification; `emit` runs on a helper thread at the end of the
    /// window unless an emit is already pending. Never blocks the caller.
    pub(crate) fn notify(&self, emit: impl FnOnce() + Send + 'static) {
        if self.scheduled.swap(true, Ordering::AcqRel) {
            return;
        }
        let scheduled = self.scheduled.clone();
        let window = self.window;
        std::thread::spawn(move || {
            std::thread::sleep(window);
            // Clear before emitting so a notification arriving during the emit
            // opens the next window instead of being lost.
            scheduled.store(false, Ordering::Release);
            emit();
        });
    }
}

/// 在应用 setup 阶段调用一次，注入 AppHandle。
///
/// 重复调用是无害的（OnceLock 仅首次写入生效），但应用启动期只该被
/// `lib.rs::run` 调一次。
pub fn init(handle: AppHandle) {
    if APP_HANDLE.set(handle).is_err() {
        log::debug!("usage_events::init 重复调用，已忽略");
    } else {
        log::info!("[usage-event] AppHandle 已注入，事件推送启用");
    }
}

/// 通知前端有新的使用日志写入。
///
/// 调用方**不**需要持有 AppHandle，可以从任意线程/任意写入路径调用。
/// 内部按 [`THROTTLE_WINDOW`] 节流合并，绝不阻塞调用线程。
pub fn notify_log_recorded() {
    // AppHandle 未注入（典型出现在单元测试或 setup 之前）：直接放弃。
    let Some(handle) = APP_HANDLE.get() else {
        return;
    };
    let handle = handle.clone();
    throttle().notify(move || {
        if let Err(e) = handle.emit(EVENT_USAGE_LOG_RECORDED, ()) {
            log::warn!("emit {EVENT_USAGE_LOG_RECORDED} 失败: {e}");
        }
    });
}

/// Emit any app-level event to the frontend through the shared AppHandle.
/// No-op before setup (and in unit tests); failures are only logged.
pub(crate) fn emit_app_event<S: serde::Serialize + Clone>(event: &str, payload: S) {
    let Some(handle) = APP_HANDLE.get() else {
        return;
    };
    if let Err(e) = handle.emit(event, payload) {
        log::warn!("emit {event} 失败: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Instant;

    #[test]
    fn sustained_notifications_emit_at_most_once_per_window() {
        assert!(THROTTLE_WINDOW >= Duration::from_secs(1));
        let throttle = TrailingThrottle::new(THROTTLE_WINDOW);
        let emits: Arc<Mutex<Vec<Instant>>> = Arc::default();

        let start = Instant::now();
        while start.elapsed() < THROTTLE_WINDOW * 3 {
            let emits = emits.clone();
            throttle.notify(move || emits.lock().unwrap().push(Instant::now()));
            std::thread::sleep(Duration::from_millis(10));
        }
        // Let the last pending window flush.
        std::thread::sleep(THROTTLE_WINDOW + Duration::from_millis(300));

        let emits = emits.lock().unwrap();
        assert!(
            (3..=4).contains(&emits.len()),
            "expected about one emit per window, got {}",
            emits.len()
        );
        for pair in emits.windows(2) {
            assert!(
                pair[1] - pair[0] >= THROTTLE_WINDOW - Duration::from_millis(5),
                "emits {:?} apart",
                pair[1] - pair[0]
            );
        }
    }

    #[test]
    fn a_single_notification_is_delivered_after_the_window() {
        let throttle = TrailingThrottle::new(Duration::from_millis(50));
        let (tx, rx) = std::sync::mpsc::channel();
        throttle.notify(move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(2))
            .expect("trailing emit delivered");
    }
}

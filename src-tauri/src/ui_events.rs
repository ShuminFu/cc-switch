//! Proxy / provider-health change events for the UI (CCS-527).
//!
//! The frontend used to poll proxy state every 2 s and the health of every
//! provider card every 5 s. Instead, the proxy service emits
//! `proxy-state-changed` when the server starts/stops or takeover changes, and
//! the provider router emits `provider-health-changed` when it records a
//! request result. The frontend invalidates its queries on these events and
//! keeps only a slow fallback poll while the window is visible.
//!
//! Same design as `usage_events`: a global AppHandle (the emitting code paths
//! do not hold one) and debounced health events, because a busy proxy records
//! a result for every request.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use tauri::{AppHandle, Emitter};

pub const EVENT_PROXY_STATE_CHANGED: &str = "proxy-state-changed";
pub const EVENT_PROVIDER_HEALTH_CHANGED: &str = "provider-health-changed";

/// Health events within this window are merged into one (well inside the
/// 500 ms the UI has to reflect a change).
const HEALTH_DEBOUNCE: Duration = Duration::from_millis(250);

static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
static HEALTH: Debouncer = Debouncer::new();

/// Called once from setup.
pub fn init(handle: AppHandle) {
    let _ = APP_HANDLE.set(handle);
}

/// The running app, once setup has run (`None` in the CLI and in tests).
pub fn app_handle() -> Option<&'static AppHandle> {
    APP_HANDLE.get()
}

fn emit(event: &str) {
    if let Some(handle) = APP_HANDLE.get() {
        if let Err(e) = handle.emit(event, ()) {
            log::warn!("emit {event} failed: {e}");
        }
    }
}

/// The proxy started/stopped, takeover or the active target changed.
pub fn emit_proxy_state_changed() {
    emit(EVENT_PROXY_STATE_CHANGED);
}

pub const EVENT_BUDGET_ALERT: &str = "budget-alert";

/// A spend budget crossed 80 % or 100 % (CCS-701).
pub fn emit_budget_alert<T: serde::Serialize + Clone>(alert: &T) {
    if let Some(handle) = APP_HANDLE.get() {
        if let Err(e) = handle.emit(EVENT_BUDGET_ALERT, alert.clone()) {
            log::warn!("emit {EVENT_BUDGET_ALERT} failed: {e}");
        }
    }
}

pub const EVENT_LOW_BALANCE: &str = "low-balance";

/// A provider's prepaid balance fell below its routing threshold
/// (CCS-1307).
pub fn emit_low_balance<T: serde::Serialize + Clone>(alert: &T) {
    if let Some(handle) = APP_HANDLE.get() {
        if let Err(e) = handle.emit(EVENT_LOW_BALANCE, alert.clone()) {
            log::warn!("emit {EVENT_LOW_BALANCE} failed: {e}");
        }
    }
}

/// A provider's health record was updated (debounced).
pub fn emit_provider_health_changed() {
    if APP_HANDLE.get().is_none() {
        return;
    }
    HEALTH.schedule(HEALTH_DEBOUNCE, || emit(EVENT_PROVIDER_HEALTH_CHANGED));
}

/// Merges calls made while an emission is pending into that emission.
struct Debouncer {
    scheduled: AtomicBool,
}

impl Debouncer {
    const fn new() -> Self {
        Self {
            scheduled: AtomicBool::new(false),
        }
    }

    /// Run `fire` once after `window`, unless a run is already pending.
    /// Returns whether this call scheduled a new run.
    fn schedule(&'static self, window: Duration, fire: impl FnOnce() + Send + 'static) -> bool {
        if self.scheduled.swap(true, Ordering::AcqRel) {
            return false;
        }
        std::thread::spawn(move || {
            std::thread::sleep(window);
            // Clear before firing so a change during emit schedules a new run.
            self.scheduled.store(false, Ordering::Release);
            fire();
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn debouncer_merges_bursts_and_rearms() {
        static D: Debouncer = Debouncer::new();
        static FIRED: AtomicUsize = AtomicUsize::new(0);
        let window = Duration::from_millis(50);

        let scheduled: Vec<bool> = (0..20)
            .map(|_| {
                D.schedule(window, || {
                    FIRED.fetch_add(1, Ordering::SeqCst);
                })
            })
            .collect();
        assert_eq!(scheduled.iter().filter(|s| **s).count(), 1);

        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(FIRED.load(Ordering::SeqCst), 1);

        // After the window a new change schedules a new emission.
        assert!(D.schedule(window, || {
            FIRED.fetch_add(1, Ordering::SeqCst);
        }));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(FIRED.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn emitting_without_app_handle_is_a_no_op() {
        emit_proxy_state_changed();
        emit_provider_health_changed();
    }
}

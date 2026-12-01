//! In-process event bus for `events.subscribe` (EX-05).
//!
//! Services publish here at the same places the UI learns about a change
//! (`ProviderService::switch`, the failover hot switch, usage-log writes,
//! budget thresholds, MCP / prompt toggles, project activation), so a
//! subscriber sees changes made in the window, the tray, the proxy or over
//! the API alike. Publishing never blocks and is a no-op while nobody is
//! subscribed. Payloads are the small JSON objects listed in
//! [`super::spec::EVENTS`]; they never carry secrets.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::broadcast;

/// Events a slow subscriber may fall behind before it gets `events.lagged`.
const CAPACITY: usize = 256;
/// Bursty events (usage logs, proxy state) are coalesced over this window.
const DEBOUNCE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq)]
pub struct ApiEvent {
    pub name: String,
    pub data: Value,
    /// Unix milliseconds.
    pub ts: i64,
}

fn bus() -> &'static broadcast::Sender<ApiEvent> {
    static BUS: OnceLock<broadcast::Sender<ApiEvent>> = OnceLock::new();
    BUS.get_or_init(|| broadcast::channel(CAPACITY).0)
}

/// A new receiver for every published event.
pub fn subscribe() -> broadcast::Receiver<ApiEvent> {
    bus().subscribe()
}

/// Whether anyone is subscribed (callers may skip building payloads).
pub fn has_subscribers() -> bool {
    bus().receiver_count() > 0
}

/// Publish `name` with `data` to every subscriber.
pub fn publish(name: &str, data: Value) {
    if !has_subscribers() {
        return;
    }
    let _ = bus().send(ApiEvent {
        name: name.to_string(),
        data,
        ts: chrono::Utc::now().timestamp_millis(),
    });
}

/// Publish `name` (empty payload) at most once per [`DEBOUNCE`] window;
/// `flag` is the caller's own "already scheduled" marker.
pub fn publish_coalesced(flag: &'static AtomicBool, name: &'static str) {
    if !has_subscribers() || flag.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(DEBOUNCE);
        flag.store(false, Ordering::Release);
        publish(name, Value::Object(Default::default()));
    });
}

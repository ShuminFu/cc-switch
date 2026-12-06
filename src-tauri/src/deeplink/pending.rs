//! Backend queue of parsed deep-link import requests.
//!
//! The `deeplink-import` event is fire-and-forget: a link that arrives before
//! the webview has registered its listener (cold start, or a window rebuilt
//! when leaving lightweight mode) would otherwise be lost. Every successfully
//! parsed request is therefore pushed here first, and the frontend *pulls* the
//! queue (`take_pending_deeplinks`) on mount and whenever the event fires.
//! Draining empties the queue, so each request is delivered exactly once.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::DeepLinkImportRequest;

/// Maximum number of requests kept while nobody drains the queue.
pub(crate) const MAX_PENDING: usize = 5;

/// Bounded FIFO of deep-link import requests (poison tolerant).
pub(crate) struct PendingQueue {
    inner: Mutex<VecDeque<DeepLinkImportRequest>>,
}

impl PendingQueue {
    pub(crate) const fn new() -> Self {
        Self {
            inner: Mutex::new(VecDeque::new()),
        }
    }

    /// Append a request; when the queue is full the oldest request is dropped.
    pub(crate) fn push(&self, req: DeepLinkImportRequest) {
        let mut queue = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        while queue.len() >= MAX_PENDING {
            if let Some(dropped) = queue.pop_front() {
                log::warn!(
                    "Deep link queue full ({MAX_PENDING}); dropping oldest request: resource={}, name={:?}",
                    dropped.resource,
                    dropped.name
                );
            }
        }
        queue.push_back(req);
    }

    /// Remove and return every queued request in FIFO order.
    pub(crate) fn drain(&self) -> Vec<DeepLinkImportRequest> {
        let mut queue = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        queue.drain(..).collect()
    }
}

static PENDING: PendingQueue = PendingQueue::new();

/// Queue a parsed request for the frontend (see module docs).
pub(crate) fn push_pending(req: DeepLinkImportRequest) {
    PENDING.push(req);
}

/// Take every queued request; subsequent calls return an empty list until a new
/// request is pushed.
pub(crate) fn drain_pending() -> Vec<DeepLinkImportRequest> {
    PENDING.drain()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(name: &str) -> DeepLinkImportRequest {
        DeepLinkImportRequest {
            version: "v1".to_string(),
            resource: "provider".to_string(),
            name: Some(name.to_string()),
            ..Default::default()
        }
    }

    fn names(reqs: &[DeepLinkImportRequest]) -> Vec<String> {
        reqs.iter()
            .map(|r| r.name.clone().unwrap_or_default())
            .collect()
    }

    #[test]
    fn drain_returns_pushed_in_order_once() {
        let queue = PendingQueue::new();
        queue.push(req("a"));
        queue.push(req("b"));
        queue.push(req("c"));

        assert_eq!(names(&queue.drain()), vec!["a", "b", "c"]);
        assert!(queue.drain().is_empty(), "drain must empty the queue");
    }

    #[test]
    fn drain_on_empty_returns_empty() {
        let queue = PendingQueue::new();
        assert!(queue.drain().is_empty());
    }

    #[test]
    fn push_caps_queue_and_drops_oldest() {
        let queue = PendingQueue::new();
        for i in 0..(MAX_PENDING + 2) {
            queue.push(req(&format!("r{i}")));
        }

        let drained = queue.drain();
        assert_eq!(drained.len(), MAX_PENDING);
        assert_eq!(names(&drained), vec!["r2", "r3", "r4", "r5", "r6"]);
    }

    #[test]
    fn queue_survives_poisoned_lock() {
        let queue = std::sync::Arc::new(PendingQueue::new());
        queue.push(req("before"));

        let poisoner = std::sync::Arc::clone(&queue);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.inner.lock().unwrap();
            panic!("poison the lock");
        })
        .join();
        assert!(queue.inner.is_poisoned());

        queue.push(req("after"));
        assert_eq!(names(&queue.drain()), vec!["before", "after"]);
    }
}

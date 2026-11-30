//! Per-request metadata shared by the proxy pipeline (PX-02/03/04/05/08/09).
//!
//! A [`RequestMeta`] is created by the request-tools middleware for every
//! proxied API call and travels in the request extensions. Handlers, the
//! forwarder and the usage logger annotate it (matched routing rule, queue
//! wait, cache hit) and the logger copies the annotations into
//! `proxy_request_logs`. Side requests (replay / shadow) carry a
//! [`SideRequest`] that pins the provider and diverts logging to
//! `proxy_tagged_logs`, so they never count toward limits or budgets.

use std::sync::{Arc, Mutex};

/// Tag of a request that does not belong to normal client traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTag {
    /// PX-04: a captured request re-sent to another provider by the user.
    Replay,
    /// PX-05: a sampled duplicate sent to the shadow provider.
    Shadow,
}

impl SideTag {
    pub fn as_str(self) -> &'static str {
        match self {
            SideTag::Replay => "replay",
            SideTag::Shadow => "shadow",
        }
    }
}

/// A side request: forced to one provider, isolated from breakers, sticky
/// pins, failover switches and usage limits.
#[derive(Debug, Clone)]
pub struct SideRequest {
    pub tag: SideTag,
    pub provider_id: String,
    /// The provider that served the original request (for comparisons).
    pub primary_provider_id: Option<String>,
    /// Captured bodies of the original request (replay).
    pub source_capture_id: Option<String>,
}

/// Request tag stored on `proxy_request_logs.request_tag` for cache hits.
pub const TAG_CACHE_HIT: &str = "cache_hit";

/// Annotations copied into the usage log row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequestLogExtras {
    pub routing_rule_id: Option<String>,
    pub routing_rule_name: Option<String>,
    pub queue_wait_ms: Option<u64>,
    pub request_tag: Option<String>,
    pub capture_id: Option<String>,
}

/// Outcome of a side request once it has been logged.
#[derive(Debug, Clone, Default)]
pub struct SideLogSummary {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub total_cost_usd: String,
}

#[derive(Debug, Default)]
struct MetaInner {
    routing_rule: Option<(String, String)>,
    queue_wait_ms: Option<u64>,
    tag: Option<String>,
    captured: bool,
    side_summary: Option<SideLogSummary>,
}

#[derive(Debug)]
pub struct RequestMeta {
    /// Key of the captured bodies (`proxy_request_bodies.capture_id`).
    pub capture_id: String,
    pub side: Option<SideRequest>,
    inner: Mutex<MetaInner>,
    /// Signalled once a side request has been logged.
    pub logged: tokio::sync::Notify,
}

impl Default for RequestMeta {
    fn default() -> Self {
        Self::new(None)
    }
}

impl RequestMeta {
    pub fn new(side: Option<SideRequest>) -> Self {
        Self {
            capture_id: uuid::Uuid::new_v4().simple().to_string(),
            side,
            inner: Mutex::new(MetaInner::default()),
            logged: tokio::sync::Notify::new(),
        }
    }

    pub fn shared(side: Option<SideRequest>) -> Arc<Self> {
        Arc::new(Self::new(side))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MetaInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_routing_rule(&self, id: &str, name: &str) {
        self.lock().routing_rule = Some((id.to_string(), name.to_string()));
    }

    pub fn set_queue_wait_ms(&self, waited: Option<u64>) {
        if waited.is_some() {
            self.lock().queue_wait_ms = waited;
        }
    }

    pub fn set_tag(&self, tag: &str) {
        self.lock().tag = Some(tag.to_string());
    }

    /// Bodies of this request are being captured (PX-03).
    pub fn mark_captured(&self) {
        self.lock().captured = true;
    }

    pub fn set_side_summary(&self, summary: SideLogSummary) {
        self.lock().side_summary = Some(summary);
        self.logged.notify_waiters();
        self.logged.notify_one();
    }

    pub fn side_summary(&self) -> Option<SideLogSummary> {
        self.lock().side_summary.clone()
    }

    /// The annotations that go into `proxy_request_logs`.
    pub fn log_extras(&self) -> RequestLogExtras {
        let inner = self.lock();
        RequestLogExtras {
            routing_rule_id: inner.routing_rule.as_ref().map(|(id, _)| id.clone()),
            routing_rule_name: inner.routing_rule.as_ref().map(|(_, n)| n.clone()),
            queue_wait_ms: inner.queue_wait_ms,
            request_tag: inner.tag.clone(),
            capture_id: inner.captured.then(|| self.capture_id.clone()),
        }
    }
}

/// Fetch the request's metadata from its extensions.
pub fn from_extensions(extensions: &http::Extensions) -> Option<Arc<RequestMeta>> {
    extensions.get::<Arc<RequestMeta>>().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_include_capture_id_only_when_captured() {
        let meta = RequestMeta::new(None);
        meta.set_routing_rule("r1", "Haiku → cheap");
        meta.set_queue_wait_ms(Some(120));
        meta.set_queue_wait_ms(None);
        let extras = meta.log_extras();
        assert_eq!(extras.routing_rule_id.as_deref(), Some("r1"));
        assert_eq!(extras.routing_rule_name.as_deref(), Some("Haiku → cheap"));
        assert_eq!(extras.queue_wait_ms, Some(120));
        assert_eq!(extras.capture_id, None);
        meta.mark_captured();
        assert_eq!(meta.log_extras().capture_id, Some(meta.capture_id.clone()));
    }
}

//! In-memory proxy metrics (CCS-308), exposed via `get_proxy_metrics`.

use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// Upper bounds (ms) of the time-to-first-token histogram buckets.
pub const TTFB_BUCKETS_MS: [u64; 8] = [250, 500, 1_000, 2_000, 5_000, 10_000, 30_000, u64::MAX];

#[derive(Default)]
pub struct ProxyMetrics {
    requests: AtomicU64,
    attempts: AtomicU64,
    failovers: AtomicU64,
    breaker_opened: AtomicU64,
    stream_failures: AtomicU64,
    upstream_errors: AtomicU64,
    ttfb: [AtomicU64; 8],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyMetricsSnapshot {
    pub requests: u64,
    pub attempts: u64,
    pub failovers: u64,
    pub breaker_opened: u64,
    pub stream_failures: u64,
    pub upstream_errors: u64,
    /// `(upper_bound_ms, count)`; the last bucket's bound is `null` (∞).
    pub ttfb_histogram: Vec<(Option<u64>, u64)>,
}

pub fn global() -> &'static ProxyMetrics {
    static METRICS: OnceLock<ProxyMetrics> = OnceLock::new();
    METRICS.get_or_init(ProxyMetrics::default)
}

impl ProxyMetrics {
    pub fn request_started(&self) {
        self.requests.fetch_add(1, Ordering::Relaxed);
    }
    pub fn attempt(&self) {
        self.attempts.fetch_add(1, Ordering::Relaxed);
    }
    pub fn failover(&self) {
        self.failovers.fetch_add(1, Ordering::Relaxed);
    }
    pub fn breaker_opened(&self) {
        self.breaker_opened.fetch_add(1, Ordering::Relaxed);
    }
    pub fn stream_failure(&self) {
        self.stream_failures.fetch_add(1, Ordering::Relaxed);
    }
    pub fn upstream_error(&self) {
        self.upstream_errors.fetch_add(1, Ordering::Relaxed);
    }
    pub fn first_token(&self, ms: u64) {
        let idx = TTFB_BUCKETS_MS
            .iter()
            .position(|bound| ms <= *bound)
            .unwrap_or(TTFB_BUCKETS_MS.len() - 1);
        self.ttfb[idx].fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> ProxyMetricsSnapshot {
        ProxyMetricsSnapshot {
            requests: self.requests.load(Ordering::Relaxed),
            attempts: self.attempts.load(Ordering::Relaxed),
            failovers: self.failovers.load(Ordering::Relaxed),
            breaker_opened: self.breaker_opened.load(Ordering::Relaxed),
            stream_failures: self.stream_failures.load(Ordering::Relaxed),
            upstream_errors: self.upstream_errors.load(Ordering::Relaxed),
            ttfb_histogram: TTFB_BUCKETS_MS
                .iter()
                .zip(self.ttfb.iter())
                .map(|(bound, count)| {
                    (
                        (*bound != u64::MAX).then_some(*bound),
                        count.load(Ordering::Relaxed),
                    )
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_buckets() {
        let m = ProxyMetrics::default();
        m.first_token(100);
        m.first_token(600);
        m.first_token(1_000_000);
        let snap = m.snapshot();
        assert_eq!(snap.ttfb_histogram[0], (Some(250), 1));
        assert_eq!(snap.ttfb_histogram[2], (Some(1_000), 1));
        assert_eq!(snap.ttfb_histogram[7], (None, 1));
    }
}

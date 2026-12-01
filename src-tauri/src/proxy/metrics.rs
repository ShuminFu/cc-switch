//! In-memory proxy metrics (CCS-308), exposed via `get_proxy_metrics`.
//!
//! CCS-707 adds per-`(app, provider, model)` series — requests by status
//! class, tokens, cost, latency and TTFT histograms — fed by the usage
//! recorder, and the Prometheus text exposition served on the opt-in
//! `GET /metrics` route (see [`prometheus`]). Model label cardinality is
//! capped: the first [`MAX_MODEL_LABELS`] distinct models keep their own
//! label and every later one is reported as `other`, so a counter never
//! moves from one series to another while the process runs.

pub mod prometheus;

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Upper bounds (ms) of the time-to-first-token histogram buckets.
pub const TTFB_BUCKETS_MS: [u64; 8] = [250, 500, 1_000, 2_000, 5_000, 10_000, 30_000, u64::MAX];

/// Distinct model labels kept before new models fold into `other`.
pub const MAX_MODEL_LABELS: usize = 20;
/// Label used for models beyond [`MAX_MODEL_LABELS`].
pub const OTHER_MODEL_LABEL: &str = "other";

/// Upper bounds (seconds) of the request latency histogram (`+Inf` implied).
pub const LATENCY_BUCKETS_S: [f64; 10] = [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0];
/// Upper bounds (seconds) of the labelled TTFT histogram (`+Inf` implied).
pub const TTFT_BUCKETS_S: [f64; 9] = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0];

#[derive(Default)]
pub struct ProxyMetrics {
    requests: AtomicU64,
    attempts: AtomicU64,
    failovers: AtomicU64,
    breaker_opened: AtomicU64,
    stream_failures: AtomicU64,
    upstream_errors: AtomicU64,
    ttfb: [AtomicU64; 8],
    labelled: Mutex<LabelledMetrics>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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

/// Series key of the labelled metrics.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SeriesKey {
    pub app: String,
    pub provider: String,
    pub model: String,
}

/// A histogram with fixed bounds.
#[derive(Debug, Clone, Default)]
pub struct Histogram {
    /// Count per bucket (not cumulative); the extra last slot is `+Inf`.
    pub counts: Vec<u64>,
    pub sum: f64,
    pub count: u64,
}

impl Histogram {
    fn observe(&mut self, bounds: &[f64], value: f64) {
        if self.counts.len() != bounds.len() + 1 {
            self.counts = vec![0; bounds.len() + 1];
        }
        let idx = bounds
            .iter()
            .position(|b| value <= *b)
            .unwrap_or(bounds.len());
        self.counts[idx] += 1;
        self.sum += value;
        self.count += 1;
    }
}

/// Everything recorded for one `(app, provider, model)`.
#[derive(Debug, Clone, Default)]
pub struct SeriesStats {
    /// Requests by status class (`2xx`, `4xx`, `5xx`, …).
    pub requests: HashMap<&'static str, u64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cost_usd: f64,
    pub latency: Histogram,
    pub ttft: Histogram,
}

#[derive(Default)]
struct LabelledMetrics {
    models: HashSet<String>,
    series: HashMap<SeriesKey, SeriesStats>,
}

impl LabelledMetrics {
    fn key(&mut self, app: &str, provider: &str, model: &str) -> SeriesKey {
        let model = if model.is_empty() {
            "unknown"
        } else if self.models.contains(model) {
            model
        } else if self.models.len() < MAX_MODEL_LABELS {
            self.models.insert(model.to_string());
            model
        } else {
            OTHER_MODEL_LABEL
        };
        SeriesKey {
            app: app.to_string(),
            provider: provider.to_string(),
            model: model.to_string(),
        }
    }
}

/// One finished request, as the usage recorder sees it.
#[derive(Debug, Clone, Default)]
pub struct RequestObservation<'a> {
    pub app: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub status_code: u16,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
}

/// Status class label of an HTTP status (`2xx`, …).
pub fn status_class(status: u16) -> &'static str {
    match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    }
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

    /// Records one finished request in the labelled series (CCS-707).
    pub fn observe_request(&self, obs: &RequestObservation<'_>) {
        let Ok(mut labelled) = self.labelled.lock() else {
            return;
        };
        let key = labelled.key(obs.app, obs.provider, obs.model);
        let stats = labelled.series.entry(key).or_default();
        *stats
            .requests
            .entry(status_class(obs.status_code))
            .or_default() += 1;
        stats.input_tokens += obs.input_tokens;
        stats.output_tokens += obs.output_tokens;
        stats.cache_read_tokens += obs.cache_read_tokens;
        stats.cache_creation_tokens += obs.cache_creation_tokens;
        stats
            .latency
            .observe(&LATENCY_BUCKETS_S, obs.latency_ms as f64 / 1000.0);
        if let Some(ms) = obs.first_token_ms {
            stats.ttft.observe(&TTFT_BUCKETS_S, ms as f64 / 1000.0);
        }
    }

    /// Adds the cost of a request that [`observe_request`](Self::observe_request)
    /// already counted (pricing is resolved after the fact).
    pub fn add_cost(&self, app: &str, provider: &str, model: &str, cost_usd: f64) {
        if !(cost_usd.is_finite() && cost_usd > 0.0) {
            return;
        }
        let Ok(mut labelled) = self.labelled.lock() else {
            return;
        };
        let key = labelled.key(app, provider, model);
        labelled.series.entry(key).or_default().cost_usd += cost_usd;
    }

    /// Drops the series of a deleted provider (CCS-1003). Model labels only
    /// that provider used free their slot.
    pub fn forget_provider(&self, app: &str, provider: &str) {
        let Ok(mut labelled) = self.labelled.lock() else {
            return;
        };
        labelled
            .series
            .retain(|k, _| k.app != app || k.provider != provider);
        let in_use: HashSet<String> = labelled.series.keys().map(|k| k.model.clone()).collect();
        labelled.models.retain(|m| in_use.contains(m));
    }

    /// Copy of the labelled series, sorted by key.
    pub fn labelled_series(&self) -> Vec<(SeriesKey, SeriesStats)> {
        let Ok(labelled) = self.labelled.lock() else {
            return Vec::new();
        };
        let mut series: Vec<_> = labelled
            .series
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        series.sort_by(|a, b| a.0.cmp(&b.0));
        series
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

    fn obs(model: &str) -> RequestObservation<'_> {
        RequestObservation {
            app: "claude",
            provider: "p1",
            model,
            status_code: 200,
            latency_ms: 1500,
            first_token_ms: Some(300),
            input_tokens: 10,
            output_tokens: 5,
            ..Default::default()
        }
    }

    #[test]
    fn labelled_series_accumulate_per_key() {
        let m = ProxyMetrics::default();
        m.observe_request(&obs("model-a"));
        m.observe_request(&RequestObservation {
            status_code: 502,
            first_token_ms: None,
            ..obs("model-a")
        });
        m.add_cost("claude", "p1", "model-a", 0.25);
        let series = m.labelled_series();
        assert_eq!(series.len(), 1);
        let (key, stats) = &series[0];
        assert_eq!(key.model, "model-a");
        assert_eq!(stats.requests.get("2xx"), Some(&1));
        assert_eq!(stats.requests.get("5xx"), Some(&1));
        assert_eq!(stats.input_tokens, 20);
        assert_eq!(stats.latency.count, 2);
        assert_eq!(stats.ttft.count, 1);
        assert!((stats.cost_usd - 0.25).abs() < 1e-9);
    }

    #[test]
    fn model_cardinality_is_capped_with_other() {
        let m = ProxyMetrics::default();
        for i in 0..(MAX_MODEL_LABELS + 5) {
            m.observe_request(&obs(&format!("model-{i}")));
        }
        // An admitted model keeps its own label afterwards.
        m.observe_request(&obs("model-0"));
        let series = m.labelled_series();
        assert_eq!(series.len(), MAX_MODEL_LABELS + 1);
        let other = series
            .iter()
            .find(|(k, _)| k.model == OTHER_MODEL_LABEL)
            .expect("other series");
        assert_eq!(other.1.requests.get("2xx"), Some(&5));
        let first = series.iter().find(|(k, _)| k.model == "model-0").unwrap();
        assert_eq!(first.1.requests.get("2xx"), Some(&2));
    }
}

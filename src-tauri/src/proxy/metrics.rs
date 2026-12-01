//! In-memory proxy metrics (CCS-308), exposed via `get_proxy_metrics`.
//!
//! CCS-707 adds per-`(app, provider, model)` series — requests by status
//! class, tokens, cost, latency and TTFT histograms — fed by the usage
//! recorder, and the Prometheus text exposition served on the opt-in
//! `GET /metrics` route (see [`prometheus`]).
//!
//! The `model` label is the model sent upstream, for successes and errors
//! alike (CCS-1009). Its cardinality is capped per app: the
//! [`MAX_MODEL_LABELS`] models with the highest decaying score of
//! successful requests keep their own label, every other one is reported
//! as `other`. Failed requests never push a model into a full table, and a
//! request that never reached an upstream never admits a label; a model
//! whose score decays below a newly busy one gives up its label (its series
//! restart). Series live in [`SHARDS`] independently locked shards
//! (CCS-1108).

pub mod prometheus;
pub mod routing;

use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Upper bounds (ms) of the time-to-first-token histogram buckets.
pub const TTFB_BUCKETS_MS: [u64; 8] = [250, 500, 1_000, 2_000, 5_000, 10_000, 30_000, u64::MAX];

/// Model labels kept per app before new models fold into `other`.
pub const MAX_MODEL_LABELS: usize = 20;
/// Label used for models beyond [`MAX_MODEL_LABELS`].
pub const OTHER_MODEL_LABEL: &str = "other";
/// Half-life of a model's label score.
pub const MODEL_SCORE_HALF_LIFE: Duration = Duration::from_secs(3600);
/// Models waiting for a label that are tracked per app.
const MAX_LABEL_CANDIDATES: usize = 256;
/// Independently locked shards of the labelled series (CCS-1108).
pub const SHARDS: usize = 16;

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
    /// Model labels per app.
    labels: Mutex<HashMap<String, ModelLabels>>,
    /// Labelled series, sharded by key hash.
    shards: [Mutex<HashMap<SeriesKey, SeriesStats>>; SHARDS],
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

/// A decaying score: successful requests, halved every
/// [`MODEL_SCORE_HALF_LIFE`].
#[derive(Debug, Clone, Copy)]
struct Score {
    value: f64,
    at: Instant,
}

impl Score {
    fn at(self, now: Instant) -> f64 {
        let halves = now.saturating_duration_since(self.at).as_secs_f64()
            / MODEL_SCORE_HALF_LIFE.as_secs_f64();
        self.value * 0.5f64.powf(halves)
    }

    fn bump(&mut self, weight: f64, now: Instant) {
        self.value = self.at(now) + weight;
        self.at = now;
    }
}

/// The model labels of one app: admitted ones and models waiting for one.
#[derive(Debug, Default)]
struct ModelLabels {
    admitted: HashMap<String, Score>,
    candidates: HashMap<String, Score>,
}

/// What a model is labelled as.
enum Label {
    Own,
    Other,
    /// Admitted in place of `evicted`, whose series must go.
    Replacing(String),
}

impl ModelLabels {
    fn label(&mut self, model: &str, success: bool, local: bool, now: Instant) -> Label {
        let weight = if success { 1.0 } else { 0.0 };
        if let Some(score) = self.admitted.get_mut(model) {
            score.bump(weight, now);
            return Label::Own;
        }
        if local {
            return Label::Other;
        }
        if self.admitted.len() < MAX_MODEL_LABELS {
            let mut score = self.candidates.remove(model).unwrap_or(Score {
                value: 0.0,
                at: now,
            });
            score.bump(weight, now);
            self.admitted.insert(model.to_string(), score);
            return Label::Own;
        }
        let score = {
            let score = self.candidates.entry(model.to_string()).or_insert(Score {
                value: 0.0,
                at: now,
            });
            score.bump(weight, now);
            score.at(now)
        };
        let weakest = self
            .admitted
            .iter()
            .map(|(m, s)| (m.clone(), s.at(now)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((weakest, weakest_score)) = weakest {
            // A margin keeps two equally busy models from swapping labels.
            if success && score > weakest_score + 1.0 {
                let promoted = self.candidates.remove(model).unwrap_or(Score {
                    value: score,
                    at: now,
                });
                self.admitted.remove(&weakest);
                self.admitted.insert(model.to_string(), promoted);
                return Label::Replacing(weakest);
            }
        }
        if self.candidates.len() > MAX_LABEL_CANDIDATES {
            if let Some(coldest) = self
                .candidates
                .iter()
                .map(|(m, s)| (m.clone(), s.at(now)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(m, _)| m)
            {
                self.candidates.remove(&coldest);
            }
        }
        Label::Other
    }
}

fn shard_of(key: &SeriesKey) -> usize {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    (hasher.finish() as usize) % SHARDS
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
    /// Answered locally without reaching an upstream (no route, limits):
    /// such a request never admits a model label (CCS-1009).
    pub local_error: bool,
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

    fn shard(&self, key: &SeriesKey) -> std::sync::MutexGuard<'_, HashMap<SeriesKey, SeriesStats>> {
        self.shards[shard_of(key)]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The series key of a request to `model` (see the module docs).
    fn key(&self, app: &str, provider: &str, model: &str, success: bool, local: bool) -> SeriesKey {
        let label = if model.is_empty() {
            "unknown".to_string()
        } else {
            let decision = self
                .labels
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(app.to_string())
                .or_default()
                .label(model, success, local, Instant::now());
            match decision {
                Label::Own => model.to_string(),
                Label::Other => OTHER_MODEL_LABEL.to_string(),
                Label::Replacing(evicted) => {
                    for shard in &self.shards {
                        shard
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .retain(|k, _| k.app != app || k.model != evicted);
                    }
                    model.to_string()
                }
            }
        };
        SeriesKey {
            app: app.to_string(),
            provider: provider.to_string(),
            model: label,
        }
    }

    /// Records one finished request in the labelled series (CCS-707).
    pub fn observe_request(&self, obs: &RequestObservation<'_>) {
        let success = (200..300).contains(&obs.status_code);
        let key = self.key(obs.app, obs.provider, obs.model, success, obs.local_error);
        let mut shard = self.shard(&key);
        let stats = shard.entry(key).or_default();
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
    /// already counted (pricing is resolved after the fact); `model` is the
    /// same outbound model.
    pub fn add_cost(&self, app: &str, provider: &str, model: &str, cost_usd: f64) {
        if !(cost_usd.is_finite() && cost_usd > 0.0) {
            return;
        }
        let admitted = self
            .labels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(app)
            .is_some_and(|l| l.admitted.contains_key(model));
        let key = SeriesKey {
            app: app.to_string(),
            provider: provider.to_string(),
            model: if model.is_empty() {
                "unknown".to_string()
            } else if admitted {
                model.to_string()
            } else {
                OTHER_MODEL_LABEL.to_string()
            },
        };
        self.shard(&key).entry(key).or_default().cost_usd += cost_usd;
    }

    /// Drops the series of a deleted provider (CCS-1003).
    pub fn forget_provider(&self, app: &str, provider: &str) {
        for shard in &self.shards {
            shard
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|k, _| k.app != app || k.provider != provider);
        }
    }

    /// Copy of the labelled series, sorted by key.
    pub fn labelled_series(&self) -> Vec<(SeriesKey, SeriesStats)> {
        let mut series: Vec<_> = self
            .shards
            .iter()
            .flat_map(|shard| {
                shard
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>()
            })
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

    /// CCS-1009 AC: 30 failed bogus models do not evict real ones, and a
    /// request that never reached an upstream admits no label.
    #[test]
    fn failed_bogus_models_do_not_evict_real_ones() {
        let m = ProxyMetrics::default();
        for i in 0..MAX_MODEL_LABELS {
            for _ in 0..3 {
                m.observe_request(&obs(&format!("real-{i}")));
            }
        }
        for i in 0..30 {
            m.observe_request(&RequestObservation {
                status_code: 404,
                ..obs(&format!("bogus-{i}"))
            });
        }
        // Answered locally: never a label, even with room to spare.
        let local = ProxyMetrics::default();
        local.observe_request(&RequestObservation {
            status_code: 503,
            local_error: true,
            ..obs("typo-model")
        });
        assert_eq!(local.labelled_series()[0].0.model, OTHER_MODEL_LABEL);

        let models: std::collections::BTreeSet<String> = m
            .labelled_series()
            .into_iter()
            .map(|(k, _)| k.model)
            .collect();
        for i in 0..MAX_MODEL_LABELS {
            assert!(models.contains(&format!("real-{i}")), "real-{i} evicted");
        }
        assert!(!models.iter().any(|m| m.starts_with("bogus-")));
        let other = m
            .labelled_series()
            .into_iter()
            .find(|(k, _)| k.model == OTHER_MODEL_LABEL)
            .unwrap();
        assert_eq!(other.1.requests.get("4xx"), Some(&30));
    }

    /// CCS-1009: a model that became busy takes the label of one that
    /// went quiet (decaying top-N); counters of the evicted one restart.
    #[test]
    fn a_busy_model_replaces_a_quiet_one() {
        let mut labels = ModelLabels::default();
        let start = Instant::now();
        for i in 0..MAX_MODEL_LABELS {
            assert!(matches!(
                labels.label(&format!("old-{i}"), true, false, start),
                Label::Own
            ));
        }
        let later = start + MODEL_SCORE_HALF_LIFE * 4;
        let mut replaced = None;
        for _ in 0..3 {
            if let Label::Replacing(evicted) = labels.label("new", true, false, later) {
                replaced = Some(evicted);
            }
        }
        assert!(replaced.is_some_and(|m| m.starts_with("old-")));
        assert!(labels.admitted.contains_key("new"));
    }

    /// CCS-1009 AC: a 503 and a 200 for the same request are labelled with
    /// the same (outbound) model.
    #[test]
    fn errors_and_successes_share_the_outbound_model_label() {
        let m = ProxyMetrics::default();
        m.observe_request(&RequestObservation {
            status_code: 503,
            ..obs("upstream-model")
        });
        m.observe_request(&obs("upstream-model"));
        let series = m.labelled_series();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].0.model, "upstream-model");
        assert_eq!(series[0].1.requests.get("5xx"), Some(&1));
        assert_eq!(series[0].1.requests.get("2xx"), Some(&1));
    }
}

//! Load-balancing strategies (CCS-703).
//!
//! A strategy orders the candidates that survived the circuit breakers;
//! failover still walks that order. Every strategy is deterministic given
//! its inputs (weights + call sequence, latency samples, prices, session
//! id), which is what the tests pin:
//!
//! - `priority`: queue order (unchanged behaviour).
//! - `weighted_round_robin`: smooth weighted round robin (nginx) picks the
//!   first provider; the rest follow in priority order.
//! - `least_latency`: ascending latency EWMA (CCS-505): time to first
//!   token for streaming requests, full latency otherwise, kept apart and
//!   decaying with age (CCS-1008); providers without a recent sample go
//!   first so they get measured, and every [`EXPLORE_EVERY`]th pick tries
//!   the least recently measured one.
//! - `least_cost`: ascending expected cost of a request on the provider's
//!   (mapped) model × cost multiplier, with the provider's observed
//!   prompt-cache hit ratio (CCS-1213); unknown prices go last.
//! - `sticky_session`: rendezvous hash of the session id — a session stays on
//!   one provider, and only the sessions of a removed provider move.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Hash)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    #[default]
    Priority,
    WeightedRoundRobin,
    LeastLatency,
    LeastCost,
    StickySession,
}

impl Strategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Priority => "priority",
            Self::WeightedRoundRobin => "weighted_round_robin",
            Self::LeastLatency => "least_latency",
            Self::LeastCost => "least_cost",
            Self::StickySession => "sticky_session",
        }
    }
}

/// Smooth weighted round robin state, per (app, strategy scope).
#[derive(Default)]
pub struct RoundRobin {
    current: Mutex<HashMap<String, HashMap<String, i64>>>,
}

impl RoundRobin {
    /// Picks the next provider of `ids` for `scope` given `weight(id)`
    /// (weights below 1 count as 1). Returns its index in `ids`.
    pub fn pick(&self, scope: &str, ids: &[&str], weight: impl Fn(&str) -> u32) -> usize {
        self.pick_with(scope, ids, weight, true)
    }

    /// The provider [`Self::pick`] would choose, without advancing the
    /// rotation (routing previews).
    pub fn peek(&self, scope: &str, ids: &[&str], weight: impl Fn(&str) -> u32) -> usize {
        self.pick_with(scope, ids, weight, false)
    }

    fn pick_with(
        &self,
        scope: &str,
        ids: &[&str],
        weight: impl Fn(&str) -> u32,
        commit: bool,
    ) -> usize {
        if ids.len() <= 1 {
            return 0;
        }
        let mut all = self.current.lock().unwrap_or_else(|e| e.into_inner());
        let mut scratch;
        let current = if commit {
            all.entry(scope.to_string()).or_default()
        } else {
            scratch = all.get(scope).cloned().unwrap_or_default();
            &mut scratch
        };
        // Forget providers that left the candidate set.
        current.retain(|id, _| ids.contains(&id.as_str()));
        let mut total = 0i64;
        let mut best = 0usize;
        let mut best_value = i64::MIN;
        for (i, id) in ids.iter().enumerate() {
            let w = weight(id).max(1) as i64;
            total += w;
            let value = current.entry(id.to_string()).or_insert(0);
            *value += w;
            if *value > best_value {
                best_value = *value;
                best = i;
            }
        }
        if let Some(value) = current.get_mut(ids[best]) {
            *value -= total;
        }
        best
    }

    /// Drops a deleted provider from every rotation of `app` (CCS-1003);
    /// scopes are `"{app}:{scope}"`.
    pub fn forget(&self, app: &str, provider: &str) {
        let prefix = format!("{app}:");
        let mut all = self.current.lock().unwrap_or_else(|e| e.into_inner());
        for (scope, current) in all.iter_mut() {
            if scope.starts_with(&prefix) {
                current.remove(provider);
            }
        }
        all.retain(|_, current| !current.is_empty());
    }

    /// Whether any rotation still holds `provider`.
    #[cfg(test)]
    pub fn mentions(&self, provider: &str) -> bool {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|current| current.contains_key(provider))
    }
}

/// Half-life of a latency sample (CCS-1008): an old sample counts less
/// against a new one, and one older than two half-lives counts as unknown.
pub const LATENCY_HALF_LIFE: Duration = Duration::from_secs(600);
/// One `least_latency` pick in this many explores (about 5 %): the
/// candidate sampled least recently goes first, so a provider that was slow
/// once is measured again.
pub const EXPLORE_EVERY: u64 = 20;

#[derive(Debug, Clone, Copy)]
struct LatencySample {
    ewma: f64,
    at: Instant,
}

type LatencyKey = (String, String, bool);

/// Latency EWMAs per (app, provider) for `least_latency` (CCS-703), kept
/// apart for streaming answers (time to first token) and non-streaming
/// ones (full latency), decaying with age (CCS-1008).
pub struct LatencyTracker {
    alpha: f64,
    half_life: Duration,
    values: Mutex<HashMap<LatencyKey, LatencySample>>,
    picks: AtomicU64,
}

impl Default for LatencyTracker {
    fn default() -> Self {
        Self {
            alpha: 0.3,
            half_life: LATENCY_HALF_LIFE,
            values: Mutex::new(HashMap::new()),
            picks: AtomicU64::new(0),
        }
    }
}

impl LatencyTracker {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<LatencyKey, LatencySample>> {
        self.values.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Share of the old EWMA kept by a new sample, given the old one's age.
    fn keep(&self, age: Duration) -> f64 {
        let halves = age.as_secs_f64() / self.half_life.as_secs_f64().max(1e-9);
        (1.0 - self.alpha) * 0.5f64.powf(halves)
    }

    pub fn record(&self, app: &str, provider: &str, streaming: bool, ms: u64) {
        self.record_at(app, provider, streaming, ms, Instant::now());
    }

    pub fn record_at(&self, app: &str, provider: &str, streaming: bool, ms: u64, now: Instant) {
        let ms = ms as f64;
        let mut values = self.map();
        let key = (app.to_string(), provider.to_string(), streaming);
        let ewma = match values.get(&key) {
            Some(old) => {
                let keep = self.keep(now.saturating_duration_since(old.at));
                keep * old.ewma + (1.0 - keep) * ms
            }
            None => ms,
        };
        values.insert(key, LatencySample { ewma, at: now });
    }

    pub fn get(&self, app: &str, provider: &str, streaming: bool) -> Option<f64> {
        self.get_at(app, provider, streaming, Instant::now())
    }

    /// The EWMA, or `None` when unmeasured or older than two half-lives.
    pub fn get_at(&self, app: &str, provider: &str, streaming: bool, now: Instant) -> Option<f64> {
        let sample = *self
            .map()
            .get(&(app.to_string(), provider.to_string(), streaming))?;
        (now.saturating_duration_since(sample.at) < self.half_life * 2).then_some(sample.ewma)
    }

    /// When `provider` was last measured (`None`: never).
    pub fn sampled_at(&self, app: &str, provider: &str, streaming: bool) -> Option<Instant> {
        self.map()
            .get(&(app.to_string(), provider.to_string(), streaming))
            .map(|s| s.at)
    }

    /// Whether this pick explores (every [`EXPLORE_EVERY`]th pick).
    pub fn should_explore(&self) -> bool {
        self.picks.fetch_add(1, Ordering::Relaxed) % EXPLORE_EVERY == EXPLORE_EVERY - 1
    }

    /// Drops a deleted provider's samples (CCS-1003).
    pub fn forget(&self, app: &str, provider: &str) {
        self.map().retain(|(a, p, _), _| a != app || p != provider);
    }
}

/// Observed prompt-cache hit ratio per (app, provider) (CCS-1213):
/// cached prompt tokens / all prompt tokens, as an EWMA.
#[derive(Default)]
pub struct CacheHitTracker {
    values: Mutex<HashMap<(String, String), f64>>,
}

impl CacheHitTracker {
    const ALPHA: f64 = 0.2;

    /// Records one request's prompt: `cached` of `total` tokens were read
    /// from the cache.
    pub fn record(&self, app: &str, provider: &str, cached: u64, total: u64) {
        if total == 0 {
            return;
        }
        let ratio = (cached as f64 / total as f64).clamp(0.0, 1.0);
        let mut values = self.values.lock().unwrap_or_else(|e| e.into_inner());
        let entry = values
            .entry((app.to_string(), provider.to_string()))
            .or_insert(ratio);
        *entry = Self::ALPHA * ratio + (1.0 - Self::ALPHA) * *entry;
    }

    pub fn get(&self, app: &str, provider: &str) -> Option<f64> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(app.to_string(), provider.to_string()))
            .copied()
    }

    /// Drops a deleted provider's ratio (CCS-1003).
    pub fn forget(&self, app: &str, provider: &str) {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(app.to_string(), provider.to_string()));
    }
}

/// Stable 64-bit FNV-1a (the same on every run and platform).
fn fnv1a(parts: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0xff)) {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Rendezvous-hash order of `ids` for `session`: highest score first.
pub fn sticky_order(session: &str, ids: &[&str]) -> Vec<usize> {
    let mut scored: Vec<(u64, usize)> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (fnv1a(&[session, id]), i))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// Order of `values` ascending, `None` (unknown) placed first or last;
/// ties keep the input (priority) order.
pub fn ascending_order(values: &[Option<f64>], unknown_first: bool) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..values.len()).collect();
    idx.sort_by(|&a, &b| match (values[a], values[b]) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => {
            if unknown_first {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        }
        (Some(_), None) => {
            if unknown_first {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            }
        }
    });
    idx
}

/// Moves index `first` to the front, keeping the others in order.
pub fn first_then_rest(len: usize, first: usize) -> Vec<usize> {
    std::iter::once(first)
        .chain((0..len).filter(|i| *i != first))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_round_robin_is_smooth_and_deterministic() {
        let rr = RoundRobin::default();
        let ids = ["a", "b", "c"];
        let weights = |id: &str| match id {
            "a" => 5,
            "b" => 1,
            _ => 1,
        };
        let picks: Vec<&str> = (0..7)
            .map(|_| ids[rr.pick("claude", &ids, weights)])
            .collect();
        // nginx smooth WRR sequence for 5/1/1.
        assert_eq!(picks, ["a", "a", "b", "a", "c", "a", "a"]);
        // Equal weights alternate.
        let rr = RoundRobin::default();
        let picks: Vec<&str> = (0..4)
            .map(|_| ["x", "y"][rr.pick("s", &["x", "y"], |_| 1)])
            .collect();
        assert_eq!(picks, ["x", "y", "x", "y"]);
    }

    #[test]
    fn sticky_session_keeps_a_session_on_one_provider() {
        let ids = ["a", "b", "c"];
        let first = sticky_order("session-1", &ids)[0];
        for _ in 0..10 {
            assert_eq!(sticky_order("session-1", &ids)[0], first);
        }
        // Different sessions spread over providers.
        let chosen: std::collections::HashSet<usize> = (0..50)
            .map(|i| sticky_order(&format!("s{i}"), &ids)[0])
            .collect();
        assert_eq!(chosen.len(), 3);
        // Removing a provider other than the session's keeps it in place.
        let kept: Vec<&str> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != (first + 1) % 3)
            .map(|(_, id)| *id)
            .collect();
        assert_eq!(kept[sticky_order("session-1", &kept)[0]], ids[first]);
    }

    #[test]
    fn latency_ewma_and_ordering() {
        let t = LatencyTracker::default();
        let now = Instant::now();
        t.record_at("claude", "a", true, 100, now);
        t.record_at("claude", "a", true, 200, now);
        assert!((t.get_at("claude", "a", true, now).unwrap() - 130.0).abs() < 1e-9);
        t.record_at("claude", "b", true, 50, now);
        let values = [
            t.get_at("claude", "a", true, now),
            t.get_at("claude", "b", true, now),
            None,
        ];
        assert_eq!(ascending_order(&values, true), [2, 1, 0]);
        assert_eq!(ascending_order(&values, false), [1, 0, 2]);
        assert_eq!(ascending_order(&[Some(1.0), Some(1.0)], false), [0, 1]);
    }

    /// CCS-1008: streaming and non-streaming samples are kept apart, old
    /// samples weigh less and eventually count as unknown.
    #[test]
    fn latency_is_split_by_streaming_and_decays() {
        let t = LatencyTracker::default();
        let start = Instant::now();
        t.record_at("claude", "a", true, 200, start);
        t.record_at("claude", "a", false, 9_000, start);
        assert_eq!(t.get_at("claude", "a", true, start), Some(200.0));
        assert_eq!(t.get_at("claude", "a", false, start), Some(9_000.0));

        // One half-life later a new sample pulls harder than alpha alone.
        let later = start + LATENCY_HALF_LIFE;
        t.record_at("claude", "a", true, 100, later);
        let keep = 0.7 * 0.5;
        let expected = keep * 200.0 + (1.0 - keep) * 100.0;
        assert!((t.get_at("claude", "a", true, later).unwrap() - expected).abs() < 1e-9);

        // Two half-lives without a sample: unknown again.
        let stale = start + LATENCY_HALF_LIFE * 2;
        assert_eq!(t.get_at("claude", "a", false, stale), None);
        t.forget("claude", "a");
        assert_eq!(t.sampled_at("claude", "a", true), None);
    }

    #[test]
    fn exploration_runs_once_every_explore_every_picks() {
        let t = LatencyTracker::default();
        let explored = (0..EXPLORE_EVERY * 3)
            .filter(|_| t.should_explore())
            .count();
        assert_eq!(explored, 3);
    }

    #[test]
    fn cache_hit_ratio_is_an_ewma() {
        let t = CacheHitTracker::default();
        t.record("claude", "a", 90, 100);
        assert!((t.get("claude", "a").unwrap() - 0.9).abs() < 1e-9);
        t.record("claude", "a", 0, 100);
        assert!((t.get("claude", "a").unwrap() - 0.72).abs() < 1e-9);
        t.record("claude", "b", 5, 0);
        assert_eq!(t.get("claude", "b"), None);
        t.forget("claude", "a");
        assert_eq!(t.get("claude", "a"), None);
    }

    #[test]
    fn first_then_rest_keeps_priority_for_the_rest() {
        assert_eq!(first_then_rest(4, 2), [2, 0, 1, 3]);
    }
}

//! Load-balancing helpers for the failover queue (PX-06).
//!
//! * `weighted`: the first candidate is drawn at random proportionally to
//!   static weights; the remaining candidates follow (again weighted) so they
//!   still act as fallbacks.
//! * `fastest`: candidates are sorted by an EWMA of time-to-first-byte fed by
//!   real traffic and the active health probe. Providers without samples keep
//!   their queue position after the measured ones.
//!
//! Breaker, rate-limit and spend-limit filtering happens before ordering, so
//! those checks always apply.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// Smoothing factor: weight of the newest sample.
pub const EWMA_ALPHA: f64 = 0.3;

/// Exponentially weighted moving average.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ewma {
    value: f64,
    samples: u64,
}

impl Ewma {
    pub fn new(first: f64) -> Self {
        Self {
            value: first,
            samples: 1,
        }
    }

    pub fn update(&mut self, sample: f64) {
        self.value = EWMA_ALPHA * sample + (1.0 - EWMA_ALPHA) * self.value;
        self.samples += 1;
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn samples(&self) -> u64 {
        self.samples
    }
}

/// Per-provider TTFB EWMA, keyed by `app:provider_id`.
#[derive(Default)]
pub struct LatencyTracker {
    inner: Mutex<HashMap<String, Ewma>>,
}

impl LatencyTracker {
    pub fn record(&self, key: &str, ttfb: Duration) {
        let ms = ttfb.as_secs_f64() * 1000.0;
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(key.to_string())
            .and_modify(|e| e.update(ms))
            .or_insert_with(|| Ewma::new(ms));
    }

    /// Current EWMA in milliseconds.
    pub fn get(&self, key: &str) -> Option<f64> {
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.get(key).map(Ewma::value)
    }
}

/// Small, fast PRNG (xorshift64*) so weighted picks need no extra dependency.
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        Self::seeded(h.finish())
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `0..n` (n > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

/// Index of a weighted random pick; zero weights are only picked when all
/// weights are zero (then uniformly).
pub fn pick_weighted(weights: &[u32], rng: &mut Rng) -> usize {
    let total: u64 = weights.iter().map(|w| *w as u64).sum();
    if total == 0 {
        return rng.below(weights.len().max(1) as u64) as usize;
    }
    let mut r = rng.below(total);
    for (i, w) in weights.iter().enumerate() {
        let w = *w as u64;
        if r < w {
            return i;
        }
        r -= w;
    }
    weights.len() - 1
}

/// Reorder `items` by successive weighted draws without replacement.
pub fn weighted_order<T>(items: Vec<T>, weight: impl Fn(&T) -> u32, rng: &mut Rng) -> Vec<T> {
    let mut rest: Vec<(u32, T)> = items.into_iter().map(|t| (weight(&t), t)).collect();
    let mut out = Vec::with_capacity(rest.len());
    while !rest.is_empty() {
        let weights: Vec<u32> = rest.iter().map(|(w, _)| *w).collect();
        let i = pick_weighted(&weights, rng);
        out.push(rest.remove(i).1);
    }
    out
}

/// Stable sort by EWMA (measured first, fastest first); unmeasured keep order.
pub fn fastest_order<T>(items: Vec<T>, latency: impl Fn(&T) -> Option<f64>) -> Vec<T> {
    let mut keyed: Vec<(Option<f64>, usize, T)> = items
        .into_iter()
        .enumerate()
        .map(|(i, t)| (latency(&t), i, t))
        .collect();
    keyed.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => x.total_cmp(&y).then(a.1.cmp(&b.1)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(&b.1),
    });
    keyed.into_iter().map(|(_, _, t)| t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_picks_match_weights_within_5_percent_over_10k() {
        let weights = [5u32, 3, 2];
        let mut rng = Rng::seeded(0xC0FFEE);
        let mut counts = [0usize; 3];
        const N: usize = 10_000;
        for _ in 0..N {
            counts[pick_weighted(&weights, &mut rng)] += 1;
        }
        let total: u32 = weights.iter().sum();
        for (i, w) in weights.iter().enumerate() {
            let expected = N as f64 * *w as f64 / total as f64;
            let actual = counts[i] as f64;
            assert!(
                (actual - expected).abs() / expected <= 0.05,
                "provider {i}: expected ~{expected}, got {actual}"
            );
        }
    }

    #[test]
    fn weighted_order_first_pick_follows_weights_and_keeps_everyone() {
        let mut rng = Rng::seeded(42);
        let mut first_a = 0usize;
        const N: usize = 10_000;
        for _ in 0..N {
            let order = weighted_order(vec![("a", 3u32), ("b", 1u32)], |t| t.1, &mut rng);
            assert_eq!(order.len(), 2);
            if order[0].0 == "a" {
                first_a += 1;
            }
        }
        let share = first_a as f64 / N as f64;
        assert!((share - 0.75).abs() <= 0.75 * 0.05, "{share}");
    }

    #[test]
    fn zero_weight_is_only_a_fallback() {
        let mut rng = Rng::seeded(7);
        for _ in 0..1000 {
            let order = weighted_order(vec![("z", 0u32), ("a", 1u32)], |t| t.1, &mut rng);
            assert_eq!(order[0].0, "a");
            assert_eq!(order[1].0, "z");
        }
        // All-zero weights still produce a full order.
        let order = weighted_order(vec![1, 2, 3], |_| 0, &mut rng);
        assert_eq!(order.len(), 3);
    }

    #[test]
    fn ewma_updates_toward_new_samples() {
        let mut e = Ewma::new(100.0);
        e.update(200.0);
        assert!((e.value() - 130.0).abs() < 1e-9);
        e.update(200.0);
        assert!((e.value() - 151.0).abs() < 1e-9);
        assert_eq!(e.samples(), 3);

        let tracker = LatencyTracker::default();
        assert!(tracker.get("claude:a").is_none());
        tracker.record("claude:a", Duration::from_millis(100));
        tracker.record("claude:a", Duration::from_millis(200));
        assert!((tracker.get("claude:a").unwrap() - 130.0).abs() < 1e-6);
    }

    #[test]
    fn fastest_order_sorts_measured_and_keeps_unmeasured_last_in_order() {
        let items = vec![
            ("a", None),
            ("b", Some(300.0)),
            ("c", None),
            ("d", Some(50.0)),
        ];
        let order: Vec<&str> = fastest_order(items, |t| t.1)
            .into_iter()
            .map(|t| t.0)
            .collect();
        assert_eq!(order, vec!["d", "b", "a", "c"]);
    }
}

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
//! - `least_latency`: ascending EWMA of time-to-first-token (CCS-505);
//!   providers without samples go first so they get measured.
//! - `least_cost`: ascending price of the provider's (mapped) model ×
//!   cost multiplier, from the pricing snapshot; unknown prices go last.
//! - `sticky_session`: rendezvous hash of the session id — a session stays on
//!   one provider, and only the sessions of a removed provider move.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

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

/// EWMA of time-to-first-token per (app, provider).
pub struct LatencyTracker {
    alpha: f64,
    values: Mutex<HashMap<(String, String), f64>>,
}

impl Default for LatencyTracker {
    fn default() -> Self {
        Self {
            alpha: 0.3,
            values: Mutex::new(HashMap::new()),
        }
    }
}

impl LatencyTracker {
    pub fn record(&self, app: &str, provider: &str, ms: u64) {
        let mut values = self.values.lock().unwrap_or_else(|e| e.into_inner());
        let entry = values
            .entry((app.to_string(), provider.to_string()))
            .or_insert(ms as f64);
        *entry = self.alpha * ms as f64 + (1.0 - self.alpha) * *entry;
    }

    pub fn get(&self, app: &str, provider: &str) -> Option<f64> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(app.to_string(), provider.to_string()))
            .copied()
    }

    /// Drops a deleted provider's samples (CCS-1003).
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
        t.record("claude", "a", 100);
        t.record("claude", "a", 200);
        assert!((t.get("claude", "a").unwrap() - 130.0).abs() < 1e-9);
        t.record("claude", "b", 50);
        let values = [t.get("claude", "a"), t.get("claude", "b"), None];
        assert_eq!(ascending_order(&values, true), [2, 1, 0]);
        assert_eq!(ascending_order(&values, false), [1, 0, 2]);
        assert_eq!(ascending_order(&[Some(1.0), Some(1.0)], false), [0, 1]);
    }

    #[test]
    fn first_then_rest_keeps_priority_for_the_rest() {
        assert_eq!(first_then_rest(4, 2), [2, 0, 1, 3]);
    }
}

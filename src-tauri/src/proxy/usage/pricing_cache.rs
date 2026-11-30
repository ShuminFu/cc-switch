//! Pricing resolution cache (CCS-511).
//!
//! Resolving the cost of one proxied request used to cost two `proxy_config`
//! reads, a full provider load and up to two `model_pricing` queries. This
//! cache keeps the results in memory:
//!
//! * `(provider_id, app_type)` → effective cost multiplier and pricing-model
//!   source (provider meta overrides the per-app default);
//! * `model` → model pricing, including "no pricing" results.
//!
//! Both maps are bounded LRUs. Every entry is tagged with the database's
//! pricing generation, which the connection's SQLite update hook bumps on any
//! write to `model_pricing`, `providers` or `proxy_config` (whole-database
//! restores bump it explicitly), so a pricing update or a provider edit is
//! visible on the very next request.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rust_decimal::Decimal;

use super::calculator::ModelPricing;
use crate::proxy::kinds::PricingSource;

/// Tables whose writes invalidate the pricing cache.
pub(crate) fn invalidates_pricing(table: &str) -> bool {
    matches!(table, "model_pricing" | "providers" | "proxy_config")
}

/// Maximum number of cached model-pricing entries.
const MODEL_CAPACITY: usize = 512;
/// Maximum number of cached `(provider, app)` pricing configs.
const CONFIG_CAPACITY: usize = 256;

/// Small LRU map: eviction is O(n) but only happens on a miss with a full
/// map, which is rare at these sizes.
struct Lru<K, V> {
    capacity: usize,
    tick: u64,
    entries: HashMap<K, (V, u64)>,
}

impl<K: Eq + Hash + Clone, V: Clone> Lru<K, V> {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            tick: 0,
            entries: HashMap::new(),
        }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        self.tick += 1;
        let tick = self.tick;
        self.entries.get_mut(key).map(|(value, used)| {
            *used = tick;
            value.clone()
        })
    }

    fn insert(&mut self, key: K, value: V) {
        self.tick += 1;
        if self.entries.len() >= self.capacity && !self.entries.contains_key(&key) {
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(key, (value, self.tick));
    }

    fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

struct Inner {
    generation: u64,
    models: Lru<String, Option<ModelPricing>>,
    configs: Lru<(String, String), (Decimal, PricingSource)>,
}

impl Inner {
    /// Drop everything cached under an older generation.
    fn sync_generation(&mut self, current: u64) {
        if self.generation != current {
            self.models.clear();
            self.configs.clear();
            self.generation = current;
        }
    }
}

/// Per-database pricing cache. See the module docs.
pub(crate) struct PricingCache {
    /// Bumped by the connection's update hook (see [`invalidates_pricing`]).
    generation: Arc<AtomicU64>,
    inner: Mutex<Inner>,
    /// Number of cache misses that had to go to the database.
    db_loads: AtomicU64,
}

impl Default for PricingCache {
    fn default() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            inner: Mutex::new(Inner {
                generation: 0,
                models: Lru::new(MODEL_CAPACITY),
                configs: Lru::new(CONFIG_CAPACITY),
            }),
            db_loads: AtomicU64::new(0),
        }
    }
}

impl PricingCache {
    /// Handle for the SQLite update hook to bump the generation.
    pub(crate) fn generation_handle(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.generation)
    }

    /// Current generation; pass it back to `store_*` after a database read.
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Drop every cached entry (e.g. after the whole database was replaced).
    pub(crate) fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    fn with_inner<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> Option<T> {
        let mut inner = self.inner.lock().ok()?;
        inner.sync_generation(self.generation());
        Some(f(&mut inner))
    }

    /// Cached pricing for `model`: `Some(None)` means "known to be unpriced".
    pub(crate) fn model(&self, model: &str) -> Option<Option<ModelPricing>> {
        self.with_inner(|inner| inner.models.get(&model.to_string()))
            .flatten()
    }

    /// Store a model-pricing lookup made while `generation` was current.
    pub(crate) fn store_model(&self, generation: u64, model: &str, pricing: Option<ModelPricing>) {
        self.with_inner(|inner| {
            // A write landed while we were reading: the result may be stale.
            if inner.generation == generation {
                inner.models.insert(model.to_string(), pricing);
            }
        });
    }

    /// Cached `(cost multiplier, pricing-model source)` for a provider.
    pub(crate) fn config(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<(Decimal, PricingSource)> {
        self.with_inner(|inner| {
            inner
                .configs
                .get(&(provider_id.to_string(), app_type.to_string()))
        })
        .flatten()
    }

    pub(crate) fn store_config(
        &self,
        generation: u64,
        provider_id: &str,
        app_type: &str,
        config: (Decimal, PricingSource),
    ) {
        self.with_inner(|inner| {
            if inner.generation == generation {
                inner
                    .configs
                    .insert((provider_id.to_string(), app_type.to_string()), config);
            }
        });
    }

    /// Record a cache miss that queried the database.
    pub(crate) fn note_db_load(&self) {
        self.db_loads.fetch_add(1, Ordering::Relaxed);
    }

    /// Number of cache misses that went to the database so far.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn db_loads(&self) -> u64 {
        self.db_loads.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    fn cached_models(&self) -> usize {
        self.with_inner(|inner| inner.models.len()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pricing(input: &str) -> ModelPricing {
        ModelPricing::from_strings(input, "1", "0", "0").unwrap()
    }

    #[test]
    fn lru_evicts_least_recently_used() {
        let mut lru = Lru::new(2);
        lru.insert("a", 1);
        lru.insert("b", 2);
        assert_eq!(lru.get(&"a"), Some(1)); // "b" is now the oldest
        lru.insert("c", 3);
        assert_eq!(lru.get(&"b"), None);
        assert_eq!(lru.get(&"a"), Some(1));
        assert_eq!(lru.get(&"c"), Some(3));
        assert_eq!(lru.len(), 2);
    }

    #[test]
    fn model_cache_is_bounded() {
        let cache = PricingCache::default();
        let generation = cache.generation();
        for i in 0..(MODEL_CAPACITY + 50) {
            cache.store_model(generation, &format!("m-{i}"), Some(pricing("1")));
        }
        assert_eq!(cache.cached_models(), MODEL_CAPACITY);
    }

    #[test]
    fn stale_generation_results_are_not_stored() {
        let cache = PricingCache::default();
        let generation = cache.generation();
        cache.invalidate();
        cache.store_model(generation, "m", Some(pricing("1")));
        assert!(cache.model("m").is_none());
    }

    #[test]
    fn invalidation_clears_entries() {
        let cache = PricingCache::default();
        cache.store_model(cache.generation(), "m", None);
        assert!(matches!(cache.model("m"), Some(None)));
        cache.invalidate();
        assert!(cache.model("m").is_none());
    }
}

//! Immutable routing snapshot (CCS-512).
//!
//! Everything the request path needs to pick and price a provider —
//! providers, failover queues, per-app proxy config, pricing defaults and the
//! rectifier/optimizer settings — is read once into a [`RoutingSnapshot`] and
//! published through an [`ArcSwap`]. A request loads the current `Arc` (no
//! lock, no database call); the snapshot is rebuilt only after the SQLite
//! update hook bumped [`Database::routing_generation`], i.e. after one of the
//! tables it was built from changed.

use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::kinds::PricingSource;
use crate::proxy::types::{
    AppProxyConfig, CopilotOptimizerConfig, OptimizerConfig, RectifierConfig,
};
use arc_swap::ArcSwap;
use indexmap::IndexMap;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Apps whose traffic the proxy routes.
pub const ROUTED_APPS: &[&str] = &["claude", "claude-desktop", "codex", "gemini", "grokbuild"];

/// One app's routing inputs.
#[derive(Debug, Clone)]
pub struct AppRouting {
    pub config: AppProxyConfig,
    /// All providers of the app, in display order.
    pub providers: IndexMap<String, Provider>,
    /// Failover queue (provider ids, queue order).
    pub queue: Vec<String>,
    /// `is_current` provider in the database.
    pub db_current: Option<String>,
    pub default_cost_multiplier: Decimal,
    pub default_pricing_source: PricingSource,
}

impl AppRouting {
    fn defaults(app: &str) -> Self {
        Self {
            config: AppProxyConfig::defaults_for(app),
            providers: IndexMap::new(),
            queue: Vec::new(),
            db_current: None,
            default_cost_multiplier: Decimal::ONE,
            default_pricing_source: PricingSource::Response,
        }
    }

    /// The provider "current" for this app: the device-local setting when it
    /// names an existing provider, else the database flag.
    pub fn current_provider_id(&self, app: &str) -> Option<String> {
        app.parse::<crate::app_config::AppType>()
            .ok()
            .and_then(|app_type| crate::settings::get_current_provider(&app_type))
            .filter(|id| self.providers.contains_key(id))
            .or_else(|| self.db_current.clone())
    }

    /// Cost multiplier and pricing source of `provider_id` (provider meta
    /// overrides the app default), as `UsageLogger::resolve_pricing` resolves
    /// them — without touching the database.
    pub fn pricing_for(&self, provider_id: &str) -> (Decimal, PricingSource) {
        let meta = self
            .providers
            .get(provider_id)
            .and_then(|p| p.meta.as_ref());
        let multiplier = meta
            .and_then(|m| m.cost_multiplier.as_deref())
            .and_then(|v| Decimal::from_str(v.trim()).ok())
            .unwrap_or(self.default_cost_multiplier);
        let source = meta
            .and_then(|m| m.pricing_model_source.as_deref())
            .and_then(PricingSource::parse)
            .unwrap_or(self.default_pricing_source);
        (multiplier, source)
    }
}

/// Everything the request path reads, at one database generation.
#[derive(Debug)]
pub struct RoutingSnapshot {
    /// [`Database::routing_generation`] the snapshot was built at; `None` for
    /// the empty placeholder before the first build.
    pub generation: Option<u64>,
    pub apps: HashMap<String, AppRouting>,
    pub rectifier: RectifierConfig,
    pub optimizer: OptimizerConfig,
    pub copilot_optimizer: CopilotOptimizerConfig,
    /// Budgets, strategies, rules, retry policy (CCS-701…706).
    pub policy: super::policy::RoutingPolicy,
    /// Model prices for `least_cost` (CCS-703).
    pub prices: ModelPrices,
}

/// The `model_pricing` table in memory: (input, output) USD per million
/// tokens, looked up with the same candidates as usage pricing.
#[derive(Debug, Default, Clone)]
pub struct ModelPrices {
    rows: HashMap<String, (f64, f64)>,
}

impl ModelPrices {
    fn load(db: &Database) -> Result<Self, AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        let mut stmt = conn
            .prepare("SELECT model_id, input_cost_per_million, output_cost_per_million FROM model_pricing")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?
            .filter_map(Result::ok)
            .filter_map(|(id, input, output)| {
                Some((
                    id.to_ascii_lowercase(),
                    (input.trim().parse().ok()?, output.trim().parse().ok()?),
                ))
            })
            .collect();
        Ok(Self { rows })
    }

    #[cfg(test)]
    pub fn from_rows(rows: &[(&str, f64, f64)]) -> Self {
        Self {
            rows: rows
                .iter()
                .map(|(id, i, o)| (id.to_ascii_lowercase(), (*i, *o)))
                .collect(),
        }
    }

    /// Input + output price per million tokens of `model` (exact candidate,
    /// else the shortest dated variant `<candidate>-…`).
    pub fn blended(&self, model: &str) -> Option<f64> {
        self.split(model).map(|(i, o)| i + o)
    }

    /// (input, output) price per million tokens of `model`, looked up like
    /// [`Self::blended`].
    pub fn split(&self, model: &str) -> Option<(f64, f64)> {
        let candidates = crate::model_id::pricing_candidates(model);
        for candidate in &candidates {
            if let Some(price) = self.rows.get(&candidate.to_ascii_lowercase()) {
                return Some(*price);
            }
        }
        for candidate in &candidates {
            let prefix = format!("{}-", candidate.to_ascii_lowercase());
            if let Some((_, price)) = self
                .rows
                .iter()
                .filter(|(id, _)| id.starts_with(&prefix))
                .min_by_key(|(id, _)| id.len())
            {
                return Some(*price);
            }
        }
        None
    }
}

impl RoutingSnapshot {
    fn empty() -> Self {
        Self {
            prices: Default::default(),
            policy: Default::default(),
            generation: None,
            apps: HashMap::new(),
            rectifier: RectifierConfig::default(),
            optimizer: OptimizerConfig::default(),
            copilot_optimizer: CopilotOptimizerConfig::default(),
        }
    }

    /// The routing inputs of `app` (defaults for an app without rows).
    pub fn app(&self, app: &str) -> std::borrow::Cow<'_, AppRouting> {
        match self.apps.get(app) {
            Some(routing) => std::borrow::Cow::Borrowed(routing),
            None => std::borrow::Cow::Owned(AppRouting::defaults(app)),
        }
    }

    /// Reads a snapshot from the database (blocking).
    pub fn build(db: &Database) -> Result<Self, AppError> {
        // Read the generation first: a write racing with the build bumps it
        // again, so the next request rebuilds.
        let generation = db.routing_generation();
        let mut apps = HashMap::new();
        for app in ROUTED_APPS {
            let providers = db.get_all_providers(app)?;
            let queue = db
                .get_failover_queue(app)?
                .into_iter()
                .map(|item| item.provider_id)
                .collect();
            let db_current = db.get_current_provider(app)?;
            let (config, mut multiplier, mut source) = db.load_routing_rows_sync(app)?;
            // The Claude Desktop gateway inherits Claude's global pricing
            // defaults (it has no proxy_config row of its own).
            if *app == "claude-desktop" {
                let (_, m, s) = db.load_routing_rows_sync("claude")?;
                multiplier = m;
                source = s;
            }
            apps.insert(
                app.to_string(),
                AppRouting {
                    config,
                    providers,
                    queue,
                    db_current,
                    default_cost_multiplier: Decimal::from_str(multiplier.trim())
                        .unwrap_or(Decimal::ONE),
                    default_pricing_source: PricingSource::parse(source.trim()).unwrap_or_default(),
                },
            );
        }
        Ok(Self {
            generation: Some(generation),
            apps,
            rectifier: db.get_rectifier_config().unwrap_or_default(),
            optimizer: db.get_optimizer_config().unwrap_or_default(),
            copilot_optimizer: db.get_copilot_optimizer_config().unwrap_or_default(),
            policy: super::policy::RoutingPolicy::load(db),
            prices: ModelPrices::load(db)?,
        })
    }
}

/// The published snapshot plus its lazy rebuild.
pub struct SnapshotStore {
    db: Arc<Database>,
    current: ArcSwap<RoutingSnapshot>,
    rebuild: tokio::sync::Mutex<()>,
    builds: AtomicU64,
    /// Failed rebuilds being retried with backoff (CCS-1006).
    retry: std::sync::Mutex<Option<RetryState>>,
    /// First wait after a failed rebuild; doubles up to [`MAX_REBUILD_BACKOFF`].
    initial_backoff: Duration,
    /// Warnings logged for failed rebuilds (one per failure streak).
    warnings: AtomicU64,
    /// Test hook: the next this-many builds fail.
    #[cfg(test)]
    fail_builds: AtomicU64,
}

/// Retry state while rebuilds fail.
#[derive(Debug, Clone, Copy)]
struct RetryState {
    next_attempt: Instant,
    backoff: Duration,
}

/// First retry delay after a failed snapshot rebuild.
const INITIAL_REBUILD_BACKOFF: Duration = Duration::from_secs(1);
/// Longest retry delay after repeated failed rebuilds.
const MAX_REBUILD_BACKOFF: Duration = Duration::from_secs(30);

impl SnapshotStore {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            current: ArcSwap::from_pointee(RoutingSnapshot::empty()),
            rebuild: tokio::sync::Mutex::new(()),
            builds: AtomicU64::new(0),
            retry: std::sync::Mutex::new(None),
            initial_backoff: INITIAL_REBUILD_BACKOFF,
            warnings: AtomicU64::new(0),
            #[cfg(test)]
            fail_builds: AtomicU64::new(0),
        }
    }

    fn fresh(&self) -> Option<Arc<RoutingSnapshot>> {
        let snapshot = self.current.load_full();
        (snapshot.generation == Some(self.db.routing_generation())).then_some(snapshot)
    }

    /// The last successfully built snapshot, however old.
    fn last_good(&self) -> Option<Arc<RoutingSnapshot>> {
        let snapshot = self.current.load_full();
        snapshot.generation.is_some().then_some(snapshot)
    }

    fn retry_state(&self) -> std::sync::MutexGuard<'_, Option<RetryState>> {
        self.retry.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The current snapshot; rebuilt on the blocking pool when a routing
    /// table changed since it was built.
    ///
    /// CCS-1006: when a rebuild fails (e.g. SQLite busy during a settings
    /// write) and a snapshot was built before, that stale snapshot keeps
    /// being served; one warning is logged per failure streak and the build
    /// is retried with backoff, not on every request. Only a store that never
    /// built a snapshot reports the error.
    pub async fn load(&self) -> Result<Arc<RoutingSnapshot>, AppError> {
        if let Some(snapshot) = self.fresh() {
            return Ok(snapshot);
        }
        if let Some(stale) = self.stale_while_backing_off() {
            return Ok(stale);
        }
        let _guard = self.rebuild.lock().await;
        if let Some(snapshot) = self.fresh() {
            return Ok(snapshot);
        }
        if let Some(stale) = self.stale_while_backing_off() {
            return Ok(stale);
        }
        match self.build().await {
            Ok(snapshot) => {
                let snapshot = Arc::new(snapshot);
                self.current.store(snapshot.clone());
                self.builds.fetch_add(1, Ordering::Relaxed);
                if self.retry_state().take().is_some() {
                    log::info!("[Routing] routing snapshot rebuilt after earlier failures");
                }
                Ok(snapshot)
            }
            Err(e) => {
                let Some(stale) = self.last_good() else {
                    return Err(e);
                };
                let mut retry = self.retry_state();
                let backoff = match *retry {
                    None => {
                        self.warnings.fetch_add(1, Ordering::Relaxed);
                        log::warn!(
                            "[Routing] rebuilding the routing snapshot failed, serving the last good one: {e}"
                        );
                        self.initial_backoff
                    }
                    Some(state) => {
                        log::debug!("[Routing] routing snapshot rebuild still failing: {e}");
                        (state.backoff * 2).min(MAX_REBUILD_BACKOFF)
                    }
                };
                *retry = Some(RetryState {
                    next_attempt: Instant::now() + backoff,
                    backoff,
                });
                Ok(stale)
            }
        }
    }

    /// The last good snapshot while a failed rebuild waits for its retry.
    fn stale_while_backing_off(&self) -> Option<Arc<RoutingSnapshot>> {
        let waiting = self
            .retry_state()
            .is_some_and(|r| Instant::now() < r.next_attempt);
        if waiting {
            self.last_good()
        } else {
            None
        }
    }

    async fn build(&self) -> Result<RoutingSnapshot, AppError> {
        #[cfg(test)]
        if self
            .fail_builds
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(AppError::Database("database is locked".into()));
        }
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || RoutingSnapshot::build(&db))
            .await
            .map_err(|e| AppError::Message(format!("routing snapshot task failed: {e}")))?
    }

    /// Snapshots built since start.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn builds(&self) -> u64 {
        self.builds.load(Ordering::Relaxed)
    }

    /// Test hook: the next `n` builds fail as if the database were busy.
    #[cfg(test)]
    pub(crate) fn fail_next_builds(&self, n: u64) {
        self.fail_builds.store(n, Ordering::Release);
    }

    /// Warnings logged for failed rebuilds.
    #[cfg(test)]
    pub(crate) fn rebuild_warnings(&self) -> u64 {
        self.warnings.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(id: &str) -> Provider {
        Provider::with_id(id.to_string(), id.to_string(), json!({}), None)
    }

    #[tokio::test]
    async fn snapshot_is_rebuilt_only_after_a_routing_table_changes() {
        let db = Arc::new(Database::memory().unwrap());
        db.save_provider("claude", &provider("a")).unwrap();
        let store = SnapshotStore::new(db.clone());

        let first = store.load().await.unwrap();
        assert!(first.app("claude").providers.contains_key("a"));
        let calls = db.conn.calls();
        for _ in 0..100 {
            store.load().await.unwrap();
        }
        assert_eq!(db.conn.calls(), calls, "warm loads touch no database");
        assert_eq!(store.builds(), 1);

        db.save_provider("claude", &provider("b")).unwrap();
        let second = store.load().await.unwrap();
        assert!(second.app("claude").providers.contains_key("b"));
        assert_eq!(store.builds(), 2);

        // A write to a table the snapshot does not read keeps it warm.
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, created_at, latency_ms, status_code)
                 VALUES ('r1', 'a', 'claude', 'm', 0, 1, 200)",
                [],
            )
            .unwrap();
        }
        store.load().await.unwrap();
        assert_eq!(store.builds(), 2);
    }

    /// CCS-1006 AC: with a fault-injected build error, loads are served from
    /// the last good snapshot, one warning is logged for the streak, the build
    /// is retried only after the backoff, and recovery serves the new data.
    #[tokio::test]
    async fn failed_rebuild_serves_the_last_good_snapshot() {
        let db = Arc::new(Database::memory().unwrap());
        db.save_provider("claude", &provider("a")).unwrap();
        let mut store = SnapshotStore::new(db.clone());
        store.initial_backoff = Duration::from_millis(200);

        // Nothing built yet: the error surfaces.
        store.fail_builds.store(1, Ordering::Release);
        assert!(store.load().await.is_err());
        let good = store.load().await.unwrap();
        assert_eq!(store.builds(), 1);

        db.save_provider("claude", &provider("b")).unwrap();
        store.fail_builds.store(u64::MAX, Ordering::Release);
        for _ in 0..50 {
            let served = store.load().await.expect("served from the last snapshot");
            assert!(Arc::ptr_eq(&served, &good));
        }
        assert_eq!(store.warnings.load(Ordering::Relaxed), 1);
        // One attempt, then requests wait out the backoff.
        assert_eq!(store.fail_builds.load(Ordering::Acquire), u64::MAX - 1);

        // After the backoff the build is retried (and fails again quietly).
        tokio::time::sleep(Duration::from_millis(250)).await;
        store.load().await.unwrap();
        assert_eq!(store.fail_builds.load(Ordering::Acquire), u64::MAX - 2);
        assert_eq!(store.warnings.load(Ordering::Relaxed), 1);

        // Recovery: the next retry builds the new snapshot.
        store.fail_builds.store(0, Ordering::Release);
        tokio::time::sleep(Duration::from_millis(450)).await;
        let fresh = store.load().await.unwrap();
        assert!(fresh.app("claude").providers.contains_key("b"));
        assert_eq!(store.builds(), 2);
        assert!(store.retry_state().is_none());
    }

    #[tokio::test]
    async fn restore_invalidates_the_snapshot() {
        let db = Arc::new(Database::memory().unwrap());
        let store = SnapshotStore::new(db.clone());
        store.load().await.unwrap();
        db.invalidate_after_replace();
        store.load().await.unwrap();
        assert_eq!(store.builds(), 2);
    }

    #[test]
    fn pricing_prefers_provider_meta_over_app_default() {
        let mut routing = AppRouting::defaults("claude");
        routing.default_cost_multiplier = Decimal::from(2);
        let mut p = provider("a");
        p.meta = Some(crate::provider::ProviderMeta {
            cost_multiplier: Some("0.5".into()),
            pricing_model_source: Some("request".into()),
            ..Default::default()
        });
        routing.providers.insert("a".into(), p);
        routing.providers.insert("b".into(), provider("b"));
        assert_eq!(
            routing.pricing_for("a"),
            (Decimal::from_str("0.5").unwrap(), PricingSource::Request)
        );
        assert_eq!(
            routing.pricing_for("b"),
            (Decimal::from(2), PricingSource::Response)
        );
    }
}

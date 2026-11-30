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
}

impl SnapshotStore {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            current: ArcSwap::from_pointee(RoutingSnapshot::empty()),
            rebuild: tokio::sync::Mutex::new(()),
            builds: AtomicU64::new(0),
        }
    }

    fn fresh(&self) -> Option<Arc<RoutingSnapshot>> {
        let snapshot = self.current.load_full();
        (snapshot.generation == Some(self.db.routing_generation())).then_some(snapshot)
    }

    /// The current snapshot; rebuilt on the blocking pool when a routing
    /// table changed since it was built.
    pub async fn load(&self) -> Result<Arc<RoutingSnapshot>, AppError> {
        if let Some(snapshot) = self.fresh() {
            return Ok(snapshot);
        }
        let _guard = self.rebuild.lock().await;
        if let Some(snapshot) = self.fresh() {
            return Ok(snapshot);
        }
        let db = self.db.clone();
        let snapshot = tokio::task::spawn_blocking(move || RoutingSnapshot::build(&db))
            .await
            .map_err(|e| AppError::Message(format!("routing snapshot task failed: {e}")))??;
        let snapshot = Arc::new(snapshot);
        self.current.store(snapshot.clone());
        self.builds.fetch_add(1, Ordering::Relaxed);
        Ok(snapshot)
    }

    /// Snapshots built since start.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn builds(&self) -> u64 {
        self.builds.load(Ordering::Relaxed)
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

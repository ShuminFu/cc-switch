//! In-memory snapshot of the per-app proxy configuration read on every request.
//!
//! Without it every proxied request re-read the per-app proxy config, the
//! rectifier/optimizer settings, every provider (plus its endpoints) and the
//! failover queue from SQLite while holding the app-wide connection mutex.
//!
//! The snapshot is rebuilt lazily when the configuration generation changes.
//! The generation is bumped by the SQLite update hook for the tables the
//! snapshot is built from (see [`notify_table_changed`]); the current-provider
//! id kept in the local settings file is compared on every lookup (an in-memory
//! read), and a snapshot older than [`MAX_SNAPSHOT_AGE`] is rebuilt as a safety
//! net for changes the update hook cannot see (e.g. a whole-database restore).

use crate::app_config::AppType;
use crate::database::{run_db_blocking, Database};
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::caller_auth::CallerAuthSettings;
use crate::proxy::types::{
    AppProxyConfig, CopilotOptimizerConfig, OptimizerConfig, RectifierConfig,
};
use crate::proxy::usage::logger::PricingSettings;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Safety net for changes made without going through the update hook.
const MAX_SNAPSHOT_AGE: Duration = Duration::from_secs(30);

/// Tables whose rows feed the snapshot.
const SNAPSHOT_TABLES: &[&str] = &[
    "providers",
    "provider_endpoints",
    "proxy_config",
    "settings",
];

/// Called from the SQLite update hook with the table of every changed row.
pub(crate) fn notify_table_changed(table: &str) {
    if SNAPSHOT_TABLES.contains(&table) {
        invalidate();
    }
}

/// Force the next lookup to rebuild every app's snapshot.
pub(crate) fn invalidate() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

/// Everything a request needs to know about its app's proxy configuration.
#[derive(Debug, Clone)]
pub struct AppConfigSnapshot {
    pub app_config: AppProxyConfig,
    pub rectifier_config: RectifierConfig,
    pub optimizer_config: OptimizerConfig,
    pub copilot_optimizer_config: CopilotOptimizerConfig,
    /// Failover queue providers in queue order.
    pub failover_providers: Vec<Provider>,
    /// The effective current provider (local settings first, then the DB flag).
    pub current_provider: Option<Provider>,
    /// Cost multiplier and pricing-model source the usage logger prices with.
    pub pricing: PricingSettings,
    /// Local-settings current provider id the snapshot was built with.
    local_current_id: Option<String>,
}

struct CachedSnapshot {
    generation: u64,
    built_at: Instant,
    snapshot: Arc<AppConfigSnapshot>,
}

struct CachedCallerAuth {
    generation: u64,
    settings: Arc<CallerAuthSettings>,
}

/// Per-app snapshot cache (one per [`super::provider_router::ProviderRouter`]).
pub struct ConfigSnapshotCache {
    db: Arc<Database>,
    entries: RwLock<HashMap<String, CachedSnapshot>>,
    /// One rebuild per app at a time: concurrent misses wait for it (without
    /// holding a runtime worker) and reuse its snapshot.
    rebuilds: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    caller_auth: RwLock<Option<CachedCallerAuth>>,
    #[cfg(test)]
    builds: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    caller_auth_loads: std::sync::atomic::AtomicUsize,
}

impl ConfigSnapshotCache {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            entries: RwLock::new(HashMap::new()),
            rebuilds: Mutex::new(HashMap::new()),
            caller_auth: RwLock::new(None),
            #[cfg(test)]
            builds: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            caller_auth_loads: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// The caller token and allow-unauthenticated flag for the access guard,
    /// reloaded from SQLite only when the settings changed (CCS-208): the
    /// settings-table update hook, a token rotation, a flag change and a
    /// whole-database restore all bump the generation. Every path that replaces
    /// them does, so unlike the app snapshots this entry does not also expire
    /// with age.
    pub(crate) fn caller_auth(&self) -> Result<Arc<CallerAuthSettings>, AppError> {
        {
            let cached = self.caller_auth.read().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = cached.as_ref() {
                if cached.generation == generation() {
                    return Ok(cached.settings.clone());
                }
            }
        }

        #[cfg(test)]
        self.caller_auth_loads.fetch_add(1, Ordering::SeqCst);
        let built_generation = generation();
        let settings = Arc::new(run_db_blocking(|| CallerAuthSettings::load(&self.db))?);
        *self.caller_auth.write().unwrap_or_else(|e| e.into_inner()) = Some(CachedCallerAuth {
            generation: built_generation,
            settings: settings.clone(),
        });
        Ok(settings)
    }

    /// The current snapshot for `app_type`, rebuilt from SQLite only when the
    /// configuration changed since it was built.
    pub async fn get(&self, app_type: &str) -> Result<Arc<AppConfigSnapshot>, AppError> {
        let local_current_id = local_current_provider_id(app_type);
        if let Some(snapshot) = self.fresh(app_type, &local_current_id) {
            return Ok(snapshot);
        }

        // Misses arrive together (a generation bump, an aged snapshot at the end
        // of long streams): the first rebuilds, the rest wait here and reuse it.
        let rebuild = self.rebuild_lock(app_type);
        let _rebuilding = rebuild.lock().await;
        if let Some(snapshot) = self.fresh(app_type, &local_current_id) {
            return Ok(snapshot);
        }

        // Read the generation before building: a change during the build makes
        // the stored generation stale, so the next lookup rebuilds again.
        let built_generation = generation();
        let snapshot = Arc::new(self.build(app_type, local_current_id).await?);
        let mut entries = self.entries.write().unwrap_or_else(|e| e.into_inner());
        entries.insert(
            app_type.to_string(),
            CachedSnapshot {
                generation: built_generation,
                built_at: Instant::now(),
                snapshot: snapshot.clone(),
            },
        );
        Ok(snapshot)
    }

    /// The cached snapshot for `app_type` if nothing it was built from changed.
    fn fresh(
        &self,
        app_type: &str,
        local_current_id: &Option<String>,
    ) -> Option<Arc<AppConfigSnapshot>> {
        let entries = self.entries.read().unwrap_or_else(|e| e.into_inner());
        let cached = entries.get(app_type)?;
        (cached.generation == generation()
            && cached.built_at.elapsed() < MAX_SNAPSHOT_AGE
            && &cached.snapshot.local_current_id == local_current_id)
            .then(|| cached.snapshot.clone())
    }

    fn rebuild_lock(&self, app_type: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.rebuilds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(app_type.to_string())
            .or_default()
            .clone()
    }

    async fn build(
        &self,
        app_type: &str,
        local_current_id: Option<String>,
    ) -> Result<AppConfigSnapshot, AppError> {
        #[cfg(test)]
        self.builds.fetch_add(1, Ordering::SeqCst);

        // Every read waits for the connection mutex off the runtime workers
        // (run_db_blocking), so a busy database (an import, a restore) does not
        // stall the requests and log writes that share those workers.
        let db = &self.db;
        // A tuning stored out of range (before CCS-284) takes effect clamped.
        let app_config = db
            .get_proxy_config_for_app(app_type)
            .await?
            .with_sanitized_tuning();
        let (rectifier_config, optimizer_config, copilot_optimizer_config, all_providers) =
            run_db_blocking(|| -> Result<_, AppError> {
                Ok((
                    db.get_rectifier_config().unwrap_or_default(),
                    db.get_optimizer_config().unwrap_or_default(),
                    db.get_copilot_optimizer_config().unwrap_or_default(),
                    db.get_all_providers(app_type)?,
                ))
            })?;

        let failover_providers = if app_config.auto_failover_enabled {
            run_db_blocking(|| db.get_failover_queue(app_type))?
                .into_iter()
                .filter_map(|item| all_providers.get(&item.provider_id).cloned())
                .collect()
        } else {
            Vec::new()
        };

        let current_id = match local_current_id
            .as_ref()
            .filter(|id| all_providers.contains_key(id.as_str()))
        {
            Some(id) => Some(id.clone()),
            None => run_db_blocking(|| db.get_current_provider(app_type))?,
        };
        let current_provider = current_id.and_then(|id| all_providers.get(&id).cloned());
        let pricing = PricingSettings::load(db, app_type, all_providers.values()).await;

        Ok(AppConfigSnapshot {
            app_config,
            rectifier_config,
            optimizer_config,
            copilot_optimizer_config,
            failover_providers,
            current_provider,
            pricing,
            local_current_id,
        })
    }

    #[cfg(test)]
    pub(crate) fn build_count(&self) -> usize {
        self.builds.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn caller_auth_load_count(&self) -> usize {
        self.caller_auth_loads.load(Ordering::SeqCst)
    }
}

fn local_current_provider_id(app_type: &str) -> Option<String> {
    AppType::from_str(app_type)
        .ok()
        .and_then(|app| crate::settings::get_current_provider(&app))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestHome;
    use serde_json::json;
    use serial_test::serial;

    fn provider(id: &str) -> Provider {
        Provider::with_id(id.to_string(), id.to_uppercase(), json!({}), None)
    }

    #[tokio::test]
    #[serial]
    async fn steady_state_lookups_do_not_rebuild() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        db.save_provider("claude", &provider("a")).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let cache = ConfigSnapshotCache::new(db.clone());

        cache.get("claude").await.unwrap();
        // A first build may itself seed default rows; settle on a stable snapshot.
        cache.get("claude").await.unwrap();
        let builds = cache.build_count();
        for _ in 0..10 {
            let snapshot = cache.get("claude").await.unwrap();
            assert_eq!(
                snapshot.current_provider.as_ref().map(|p| p.id.as_str()),
                Some("a")
            );
        }
        assert_eq!(
            cache.build_count(),
            builds,
            "no SQLite reads in steady state"
        );
    }

    #[tokio::test]
    #[serial]
    async fn whole_database_import_takes_effect_on_next_lookup() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut renamed = provider("a");
        renamed.name = "Imported".to_string();
        db.save_provider("claude", &renamed).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let sql = db.export_sql_string().unwrap();
        db.save_provider("claude", &provider("a")).unwrap();

        let cache = ConfigSnapshotCache::new(db.clone());
        let name = |s: Arc<AppConfigSnapshot>| s.current_provider.as_ref().unwrap().name.clone();
        assert_eq!(name(cache.get("claude").await.unwrap()), "A");

        // The SQLite backup API does not fire the update hook.
        db.import_sql_string(&sql).unwrap();
        assert_eq!(name(cache.get("claude").await.unwrap()), "Imported");
    }

    #[tokio::test]
    #[serial]
    async fn dao_changes_take_effect_on_next_lookup() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        db.save_provider("claude", &provider("a")).unwrap();
        db.save_provider("claude", &provider("b")).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        let cache = ConfigSnapshotCache::new(db.clone());
        assert!(
            !cache
                .get("claude")
                .await
                .unwrap()
                .app_config
                .auto_failover_enabled
        );

        // Proxy config edits (flag and tuning).
        db.set_auto_failover_flag("claude", true).unwrap();
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.max_retries = 7;
        db.update_proxy_config_for_app(config.into()).await.unwrap();
        // Failover queue edit.
        db.add_to_failover_queue("claude", "b").unwrap();
        let snapshot = cache.get("claude").await.unwrap();
        assert!(snapshot.app_config.auto_failover_enabled);
        assert_eq!(snapshot.app_config.max_retries, 7);
        let queue: Vec<&str> = snapshot
            .failover_providers
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(queue, vec!["b"]);

        // Provider edit.
        let mut renamed = provider("b");
        renamed.name = "Renamed".to_string();
        db.save_provider("claude", &renamed).unwrap();
        let snapshot = cache.get("claude").await.unwrap();
        assert_eq!(snapshot.failover_providers[0].name, "Renamed");
    }

    /// CCS-284: a tuning stored before the ranges were enforced takes effect
    /// clamped, both for requests and for the breakers built from the snapshot.
    #[tokio::test]
    #[serial]
    async fn out_of_range_stored_tuning_takes_effect_clamped() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
        config.max_retries = 50;
        config.streaming_idle_timeout = 20;
        config.circuit_failure_threshold = 0;
        db.update_proxy_config_for_app(config.into()).await.unwrap();

        let snapshot = ConfigSnapshotCache::new(db.clone())
            .get("claude")
            .await
            .unwrap();
        assert_eq!(snapshot.app_config.max_retries, 10);
        assert_eq!(snapshot.app_config.streaming_idle_timeout, 60);
        assert_eq!(snapshot.app_config.circuit_failure_threshold, 1);
        assert_eq!(snapshot.app_config.non_streaming_timeout, 600);
    }
}

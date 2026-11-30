//! Per-account runtime state (CCS-606).
//!
//! Everything the manager caches for one account — Copilot token, model
//! catalog, API endpoint and the endpoint fallback deadline — lives in one
//! [`AccountState`] behind one mutex, instead of in parallel per-field maps.
//! The two async locks only serialise network refreshes (single flight); they
//! never guard data.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::{CopilotModel, CopilotToken};

#[derive(Default)]
struct Cached {
    token: Option<CopilotToken>,
    models: Option<Vec<CopilotModel>>,
    /// When `models` was fetched; `None` (entries written directly) never expires.
    models_fetched_at: Option<Instant>,
    endpoint: Option<String>,
    /// Until when the default endpoint is used after a failed lookup.
    endpoint_fallback_until: Option<Instant>,
}

/// Runtime state of one GitHub account.
#[derive(Default)]
pub(super) struct AccountState {
    cached: Mutex<Cached>,
    /// Serialises Copilot token refreshes for this account.
    pub(super) refresh_lock: tokio::sync::Mutex<()>,
    /// Serialises endpoint lookups for this account.
    pub(super) endpoint_lock: tokio::sync::Mutex<()>,
}

impl AccountState {
    fn cached(&self) -> MutexGuard<'_, Cached> {
        // The data is plain values; a panic while holding the lock cannot
        // leave it half-updated, so a poisoned lock is still usable.
        self.cached.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn token(&self) -> Option<CopilotToken> {
        self.cached().token.clone()
    }

    /// The cached token unless it is about to expire.
    pub(super) fn fresh_token(&self) -> Option<String> {
        self.cached()
            .token
            .as_ref()
            .filter(|t| !t.is_expiring_soon())
            .map(|t| t.token.clone())
    }

    pub(super) fn set_token(&self, token: CopilotToken) {
        self.cached().token = Some(token);
    }

    /// Cached models when younger than `ttl` (or written without a fetch time).
    pub(super) fn fresh_models(&self, ttl: Duration) -> Option<Vec<CopilotModel>> {
        let cached = self.cached();
        let fresh = cached.models_fetched_at.is_none_or(|at| at.elapsed() < ttl);
        cached.models.clone().filter(|_| fresh)
    }

    pub(super) fn set_models(&self, models: Vec<CopilotModel>, fetched_at: Option<Instant>) {
        let mut cached = self.cached();
        cached.models = Some(models);
        cached.models_fetched_at = fetched_at;
    }

    #[cfg(test)]
    pub(super) fn set_models_fetched_at(&self, at: Instant) {
        self.cached().models_fetched_at = Some(at);
    }

    pub(super) fn endpoint(&self) -> Option<String> {
        self.cached().endpoint.clone()
    }

    pub(super) fn set_endpoint(&self, endpoint: String) {
        self.cached().endpoint = Some(endpoint);
    }

    /// Whether a recent lookup failure still pins the default endpoint.
    pub(super) fn endpoint_fallback_active(&self) -> bool {
        self.cached()
            .endpoint_fallback_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub(super) fn set_endpoint_fallback_until(&self, until: Instant) {
        self.cached().endpoint_fallback_until = Some(until);
    }
}

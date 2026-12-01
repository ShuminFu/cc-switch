//! Per-provider concurrency and RPM / TPM limits (CCS-705).
//!
//! Optional limits of one provider, stored in the routing policy:
//! `maxConcurrency` (requests in flight), `rpm` (requests per minute) and
//! `tpm` (tokens per minute). TPM is charged with an estimate of the request
//! size when the attempt starts, corrected with the usage the upstream
//! reported once the response was logged; the estimate is scaled by the
//! provider's observed actual/estimate ratio.
//!
//! Limits are enforced on the attempt path (`forwarder/retry.rs`): an
//! attempt takes a [`LimitPermit`] before it is sent, held until the
//! response (stream included) is finished. When a provider is at its limit
//! the request either waits in the queue — at most `maxWaitMs` — or fails
//! over to the next provider at once.
//!
//! The queue is fair (CCS-1314): each waiter holds a ticket, and only the
//! ticket at the head may take a freed slot, so requests are served in
//! arrival order and a long request cannot be overtaken forever. Routing
//! rules can give requests a [`RequestPriority`]: within one provider's
//! queue every higher-priority ticket goes before any lower-priority one.

use crate::proxy::kinds::BreakerKey;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest configurable queue wait.
pub const MAX_QUEUE_WAIT_MS: u64 = 120_000;
const DEFAULT_QUEUE_WAIT_MS: u64 = 10_000;

/// What an attempt does when its provider is at a limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LimitAction {
    /// Wait for a slot, at most `max_wait_ms`, then fail over.
    #[default]
    Queue,
    /// Fail over to the next provider at once.
    Failover,
}

/// Priority class of a request in a provider's limit queue (CCS-1314),
/// set by the routing rule that matched (`priority: low`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RequestPriority {
    /// Background traffic: waits behind everything else.
    Low,
    #[default]
    Normal,
    High,
}

fn default_max_wait() -> u64 {
    DEFAULT_QUEUE_WAIT_MS
}

/// Limits of one provider; every limit is optional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub max_concurrency: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub rpm: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional = nullable))]
    pub tpm: Option<u64>,
    #[serde(default)]
    pub when_exhausted: LimitAction,
    /// Longest wait in the queue (ms).
    #[serde(default = "default_max_wait")]
    pub max_wait_ms: u64,
}

impl Default for ProviderLimits {
    fn default() -> Self {
        Self {
            max_concurrency: None,
            rpm: None,
            tpm: None,
            when_exhausted: LimitAction::Queue,
            max_wait_ms: DEFAULT_QUEUE_WAIT_MS,
        }
    }
}

impl ProviderLimits {
    pub fn is_empty(&self) -> bool {
        self.max_concurrency.is_none() && self.rpm.is_none() && self.tpm.is_none()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.max_concurrency == Some(0) || self.rpm == Some(0) || self.tpm == Some(0) {
            return Err("limits must be at least 1 (leave empty for no limit)".into());
        }
        if self.max_wait_ms > MAX_QUEUE_WAIT_MS {
            return Err(format!("queue wait must be at most {MAX_QUEUE_WAIT_MS} ms"));
        }
        Ok(())
    }

    /// Longest time an attempt may wait for a slot.
    pub fn max_wait(&self) -> Duration {
        match self.when_exhausted {
            LimitAction::Queue => Duration::from_millis(self.max_wait_ms.min(MAX_QUEUE_WAIT_MS)),
            LimitAction::Failover => Duration::ZERO,
        }
    }
}

/// The limit that stopped an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    Concurrency,
    Rpm,
    Tpm,
}

impl LimitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Concurrency => "concurrency",
            Self::Rpm => "rpm",
            Self::Tpm => "tpm",
        }
    }
}

/// An attempt that could not get a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub kind: LimitKind,
    /// "concurrency 2/2", "rpm 60/60", "tpm 98000+4000/100000".
    pub detail: String,
    /// When a slot frees up by itself (RPM/TPM window); `None` = when a
    /// request in flight ends.
    pub retry_in: Option<Duration>,
    /// How long the attempt waited before giving up.
    pub waited: Duration,
}

/// A slot taken; releases the concurrency slot when dropped.
pub struct LimitPermit {
    registry: Arc<LimitRegistry>,
    key: BreakerKey,
    concurrency: bool,
}

impl std::fmt::Debug for LimitPermit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LimitPermit")
            .field("key", &self.key)
            .finish()
    }
}

impl Drop for LimitPermit {
    fn drop(&mut self) {
        if self.concurrency {
            self.registry.release(&self.key);
        }
    }
}

#[derive(Debug)]
struct TokenCharge {
    at: Instant,
    tokens: u64,
    /// Estimate before scaling, for the correction ratio.
    raw_estimate: u64,
    trace_id: Option<String>,
    corrected: bool,
}

#[derive(Debug)]
struct KeyState {
    in_flight: u32,
    peak_in_flight: u32,
    requests: VecDeque<Instant>,
    tokens: VecDeque<TokenCharge>,
    /// Observed actual / estimated tokens (EWMA).
    ratio: f64,
    queued: u64,
    rejected: u64,
    /// Waiting tickets, in serving order (CCS-1314): by priority, then
    /// arrival.
    waiters: VecDeque<(u64, RequestPriority)>,
}

impl Default for KeyState {
    fn default() -> Self {
        Self {
            in_flight: 0,
            peak_in_flight: 0,
            requests: VecDeque::new(),
            tokens: VecDeque::new(),
            ratio: 1.0,
            queued: 0,
            rejected: 0,
            waiters: VecDeque::new(),
        }
    }
}

impl KeyState {
    fn prune(&mut self, now: Instant, window: Duration) {
        while self
            .requests
            .front()
            .is_some_and(|at| now.duration_since(*at) >= window)
        {
            self.requests.pop_front();
        }
        while self
            .tokens
            .front()
            .is_some_and(|c| now.duration_since(c.at) >= window)
        {
            self.tokens.pop_front();
        }
    }

    fn tokens_in_window(&self) -> u64 {
        self.tokens.iter().map(|c| c.tokens).sum()
    }

    /// Queues ticket `id` behind every waiter of the same or a higher
    /// priority.
    fn enqueue(&mut self, id: u64, priority: RequestPriority) {
        let at = self
            .waiters
            .iter()
            .position(|(_, p)| *p < priority)
            .unwrap_or(self.waiters.len());
        self.waiters.insert(at, (id, priority));
    }

    /// Whether a request may try for a slot now: a queued ticket only at
    /// the head (or when it was lost with a forgotten provider), a new
    /// request only when nobody of its priority or higher waits.
    fn may_try(&self, ticket: Option<u64>, priority: RequestPriority) -> bool {
        match ticket {
            Some(id) => {
                self.waiters.front().map(|(t, _)| *t) == Some(id)
                    || !self.waiters.iter().any(|(t, _)| *t == id)
            }
            None => !self.waiters.iter().any(|(_, p)| *p >= priority),
        }
    }

    fn dequeue(&mut self, id: u64) {
        self.waiters.retain(|(t, _)| *t != id);
    }
}

/// Live usage of one provider's limits (UI).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LimitUsage {
    pub provider_id: String,
    pub in_flight: u32,
    pub peak_in_flight: u32,
    pub requests_last_minute: usize,
    pub tokens_last_minute: u64,
    /// Attempts that waited in the queue / gave up, since start.
    pub queued: u64,
    pub rejected: u64,
    /// Observed actual / estimated tokens.
    pub estimate_ratio: f64,
}

/// Concurrency and rate state of every provider.
pub struct LimitRegistry {
    window: Duration,
    state: Mutex<HashMap<BreakerKey, KeyState>>,
    /// Woken whenever a slot is released or the head of a queue changes.
    released: tokio::sync::Notify,
    /// Next queue ticket (CCS-1314).
    next_ticket: std::sync::atomic::AtomicU64,
}

impl Default for LimitRegistry {
    fn default() -> Self {
        Self::with_window(Duration::from_secs(60))
    }
}

impl LimitRegistry {
    /// A registry whose RPM / TPM window is `window` (one minute in
    /// production; shorter in tests).
    pub fn with_window(window: Duration) -> Self {
        Self {
            window,
            state: Mutex::new(HashMap::new()),
            released: tokio::sync::Notify::new(),
            next_ticket: std::sync::atomic::AtomicU64::new(1),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<BreakerKey, KeyState>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Drops a deleted provider's state (CCS-1003). A permit still held
    /// releases into nothing.
    pub fn forget(&self, key: &BreakerKey) {
        self.lock().remove(key);
        self.released.notify_waiters();
    }

    fn release(&self, key: &BreakerKey) {
        if let Some(state) = self.lock().get_mut(key) {
            state.in_flight = state.in_flight.saturating_sub(1);
        }
        self.released.notify_waiters();
    }

    /// The token charge of a request whose size is estimated at
    /// `raw_estimate` tokens, scaled by what this provider reported so far.
    pub fn estimate(&self, key: &BreakerKey, raw_estimate: u64) -> u64 {
        let ratio = self.lock().get(key).map_or(1.0, |s| s.ratio);
        ((raw_estimate as f64) * ratio).round().max(1.0) as u64
    }

    /// Takes a slot now or says why not.
    pub fn try_acquire(
        self: &Arc<Self>,
        key: &BreakerKey,
        limits: &ProviderLimits,
        raw_estimate: u64,
        trace_id: Option<String>,
    ) -> Result<LimitPermit, Blocked> {
        let mut map = self.lock();
        let state = map.entry(key.clone()).or_default();
        let concurrency = self.admit(state, limits, raw_estimate, trace_id)?;
        Ok(LimitPermit {
            registry: self.clone(),
            key: key.clone(),
            concurrency,
        })
    }

    /// Takes a slot of `state` or says why not; returns whether the permit
    /// holds a concurrency slot.
    fn admit(
        &self,
        state: &mut KeyState,
        limits: &ProviderLimits,
        raw_estimate: u64,
        trace_id: Option<String>,
    ) -> Result<bool, Blocked> {
        let now = Instant::now();
        state.prune(now, self.window);
        if let Some(max) = limits.max_concurrency {
            if state.in_flight >= max {
                return Err(Blocked {
                    kind: LimitKind::Concurrency,
                    detail: format!("concurrency {}/{max}", state.in_flight),
                    retry_in: None,
                    waited: Duration::ZERO,
                });
            }
        }
        if let Some(rpm) = limits.rpm {
            if state.requests.len() >= rpm as usize {
                let oldest = state.requests[state.requests.len() - rpm as usize];
                return Err(Blocked {
                    kind: LimitKind::Rpm,
                    detail: format!("rpm {}/{rpm}", state.requests.len()),
                    retry_in: Some(self.window.saturating_sub(now.duration_since(oldest))),
                    waited: Duration::ZERO,
                });
            }
        }
        let charge = ((raw_estimate as f64) * state.ratio).round().max(1.0) as u64;
        if let Some(tpm) = limits.tpm {
            let used = state.tokens_in_window();
            // An empty window always admits one request, however large.
            if used > 0 && used + charge > tpm {
                let mut freed = 0u64;
                let mut until = None;
                for c in &state.tokens {
                    freed += c.tokens;
                    if used - freed + charge <= tpm {
                        until = Some(self.window.saturating_sub(now.duration_since(c.at)));
                        break;
                    }
                }
                return Err(Blocked {
                    kind: LimitKind::Tpm,
                    detail: format!("tpm {used}+{charge}/{tpm}"),
                    retry_in: Some(until.unwrap_or(self.window)),
                    waited: Duration::ZERO,
                });
            }
        }
        let concurrency = limits.max_concurrency.is_some();
        if concurrency {
            state.in_flight += 1;
            state.peak_in_flight = state.peak_in_flight.max(state.in_flight);
        }
        if limits.rpm.is_some() {
            state.requests.push_back(now);
        }
        if limits.tpm.is_some() {
            state.tokens.push_back(TokenCharge {
                at: now,
                tokens: charge,
                raw_estimate,
                trace_id,
                corrected: false,
            });
        }
        Ok(concurrency)
    }

    /// Takes a slot, waiting in the queue up to `limits.max_wait()`.
    /// Returns the permit and how long it waited.
    pub async fn acquire(
        self: &Arc<Self>,
        key: &BreakerKey,
        limits: &ProviderLimits,
        raw_estimate: u64,
        trace_id: Option<String>,
    ) -> Result<(LimitPermit, Duration), Blocked> {
        self.acquire_with_priority(key, limits, raw_estimate, trace_id, RequestPriority::Normal)
            .await
    }

    /// [`Self::acquire`] in the fair queue (CCS-1314): a waiting request
    /// holds a ticket and takes a slot only at the head of the queue;
    /// tickets are ordered by `priority`, then arrival.
    pub async fn acquire_with_priority(
        self: &Arc<Self>,
        key: &BreakerKey,
        limits: &ProviderLimits,
        raw_estimate: u64,
        trace_id: Option<String>,
        priority: RequestPriority,
    ) -> Result<(LimitPermit, Duration), Blocked> {
        let started = Instant::now();
        let deadline = started + limits.max_wait();
        let mut ticket: Option<u64> = None;
        loop {
            // Register for the release notification before checking, so a
            // release between the check and the wait is not missed.
            let notified = self.released.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let outcome = {
                let mut map = self.lock();
                let state = map.entry(key.clone()).or_default();
                if state.may_try(ticket, priority) {
                    match self.admit(state, limits, raw_estimate, trace_id.clone()) {
                        Ok(concurrency) => {
                            if let Some(id) = ticket {
                                state.dequeue(id);
                            }
                            Ok(concurrency)
                        }
                        Err(blocked) => Err(Some(blocked)),
                    }
                } else {
                    Err(None)
                }
            };
            let blocked = match outcome {
                Ok(concurrency) => {
                    if ticket.is_some() {
                        // The next ticket is now at the head.
                        self.released.notify_waiters();
                    }
                    let permit = LimitPermit {
                        registry: self.clone(),
                        key: key.clone(),
                        concurrency,
                    };
                    return Ok((permit, started.elapsed()));
                }
                Err(blocked) => blocked,
            };
            let now = Instant::now();
            if now >= deadline {
                let mut map = self.lock();
                let state = map.entry(key.clone()).or_default();
                state.rejected += 1;
                if let Some(id) = ticket {
                    state.dequeue(id);
                }
                // Behind-the-head waiters report the limit that holds the
                // head up.
                let mut blocked = match blocked {
                    Some(blocked) => blocked,
                    None => self.admit_probe(state, limits, raw_estimate),
                };
                drop(map);
                if ticket.is_some() {
                    self.released.notify_waiters();
                }
                blocked.waited = started.elapsed();
                return Err(blocked);
            }
            if ticket.is_none() {
                let id = self
                    .next_ticket
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut map = self.lock();
                let state = map.entry(key.clone()).or_default();
                state.enqueue(id, priority);
                state.queued += 1;
                ticket = Some(id);
            }
            let remaining = deadline - now;
            let sleep_for = blocked
                .and_then(|b| b.retry_in)
                .map_or(remaining, |d| {
                    d.max(Duration::from_millis(1)).min(remaining)
                })
                // A waiter behind the head re-checks now and then too.
                .min(Duration::from_millis(250));
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(sleep_for) => {}
            }
        }
    }

    /// The limit `state` is at, for a waiter that never reached the head.
    fn admit_probe(&self, state: &KeyState, limits: &ProviderLimits, raw_estimate: u64) -> Blocked {
        let mut copy = KeyState {
            in_flight: state.in_flight,
            requests: state.requests.clone(),
            tokens: state
                .tokens
                .iter()
                .map(|c| TokenCharge {
                    at: c.at,
                    tokens: c.tokens,
                    raw_estimate: c.raw_estimate,
                    trace_id: None,
                    corrected: c.corrected,
                })
                .collect(),
            ratio: state.ratio,
            ..Default::default()
        };
        match self.admit(&mut copy, limits, raw_estimate, None) {
            Err(blocked) => blocked,
            Ok(_) => Blocked {
                kind: LimitKind::Concurrency,
                detail: format!("queued behind {} requests", state.waiters.len()),
                retry_in: None,
                waited: Duration::ZERO,
            },
        }
    }

    /// Replaces the estimated charge of request `trace_id` by the tokens the
    /// upstream reported, and updates the provider's estimate ratio.
    pub fn correct(&self, key: &BreakerKey, trace_id: &str, actual_tokens: u64) {
        let mut map = self.lock();
        let Some(state) = map.get_mut(key) else {
            return;
        };
        let Some(charge) = state
            .tokens
            .iter_mut()
            .find(|c| !c.corrected && c.trace_id.as_deref() == Some(trace_id))
        else {
            return;
        };
        charge.tokens = actual_tokens;
        charge.corrected = true;
        if charge.raw_estimate > 0 && actual_tokens > 0 {
            let observed = (actual_tokens as f64 / charge.raw_estimate as f64).clamp(0.1, 10.0);
            state.ratio = 0.7 * state.ratio + 0.3 * observed;
        }
        drop(map);
        // Freed tokens may admit a queued request.
        self.released.notify_waiters();
    }

    /// Live usage of `app`'s providers.
    pub fn usage(&self, app: &str) -> Vec<LimitUsage> {
        let now = Instant::now();
        let mut map = self.lock();
        let mut out: Vec<LimitUsage> = map
            .iter_mut()
            .filter(|(key, _)| key.app == app)
            .map(|(key, state)| {
                state.prune(now, self.window);
                LimitUsage {
                    provider_id: key.provider.clone(),
                    in_flight: state.in_flight,
                    peak_in_flight: state.peak_in_flight,
                    requests_last_minute: state.requests.len(),
                    tokens_last_minute: state.tokens_in_window(),
                    queued: state.queued,
                    rejected: state.rejected,
                    estimate_ratio: state.ratio,
                }
            })
            .collect();
        out.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        out
    }
}

/// Raw token estimate of a request body: its text size / 4 (the same
/// estimate routing rules use for context size).
pub fn estimate_request_tokens(body: &serde_json::Value) -> u64 {
    crate::proxy::routing::rules::features_of("", body)
        .context_tokens
        .max(1)
}

/// Registry entry of an inbound API key's own limits (CCS-1308): `key:<id>`,
/// apart from every app's provider entries.
pub fn inbound_key_slot(key_id: &str) -> BreakerKey {
    BreakerKey::new("key", key_id)
}

impl LimitRegistry {
    /// Takes a slot of inbound key `key_id`'s limits without waiting
    /// (CCS-1308). The permit holds a concurrency slot until dropped. The
    /// TPM charge is an estimate; [`Self::correct`] with
    /// [`inbound_key_slot`] and `trace_id` replaces it by the actual usage.
    pub fn try_acquire_for_key(
        self: &Arc<Self>,
        key_id: &str,
        limits: &ProviderLimits,
        raw_estimate: u64,
        trace_id: Option<String>,
    ) -> Result<LimitPermit, Blocked> {
        let slot = inbound_key_slot(key_id);
        let result = self.try_acquire(&slot, limits, raw_estimate, trace_id);
        if result.is_err() {
            if let Some(state) = self.lock().get_mut(&slot) {
                state.rejected += 1;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn key() -> BreakerKey {
        BreakerKey::new("claude", "a")
    }

    fn limits(c: Option<u32>, rpm: Option<u32>, tpm: Option<u64>, wait_ms: u64) -> ProviderLimits {
        ProviderLimits {
            max_concurrency: c,
            rpm,
            tpm,
            when_exhausted: LimitAction::Queue,
            max_wait_ms: wait_ms,
        }
    }

    /// CCS-1314 AC: ten queued requests are served in arrival order.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn queued_requests_are_served_in_arrival_order() {
        let registry = Arc::new(LimitRegistry::default());
        let limits = limits(Some(1), None, None, 10_000);
        let (holder, _) = registry.acquire(&key(), &limits, 1, None).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for i in 0..10u64 {
            let (shared, limits, order) = (registry.clone(), limits.clone(), order.clone());
            tasks.push(tokio::spawn(async move {
                let (permit, _) = shared.acquire(&key(), &limits, 1, None).await.unwrap();
                order.lock().unwrap().push(i);
                tokio::time::sleep(Duration::from_millis(5)).await;
                drop(permit);
            }));
            // Arrival order: wait until this request holds its ticket.
            while registry.usage("claude")[0].queued < i + 1 {
                tokio::task::yield_now().await;
            }
        }
        drop(holder);
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(*order.lock().unwrap(), (0..10).collect::<Vec<_>>());
    }

    /// CCS-1314 AC: a low-priority request never runs ahead of a high one,
    /// whatever their arrival order; a new request does not overtake the
    /// waiting queue of its own priority.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn low_priority_never_runs_ahead_of_high() {
        let registry = Arc::new(LimitRegistry::default());
        let limits = limits(Some(1), None, None, 10_000);
        let (holder, _) = registry.acquire(&key(), &limits, 1, None).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        let arrivals = [
            ("low-1", RequestPriority::Low),
            ("low-2", RequestPriority::Low),
            ("high-1", RequestPriority::High),
            ("normal-1", RequestPriority::Normal),
            ("high-2", RequestPriority::High),
        ];
        for (i, (name, priority)) in arrivals.into_iter().enumerate() {
            let (shared, limits, order) = (registry.clone(), limits.clone(), order.clone());
            tasks.push(tokio::spawn(async move {
                let (permit, _) = shared
                    .acquire_with_priority(&key(), &limits, 1, None, priority)
                    .await
                    .unwrap();
                order.lock().unwrap().push(name);
                tokio::time::sleep(Duration::from_millis(5)).await;
                drop(permit);
            }));
            while registry.usage("claude")[0].queued < i as u64 + 1 {
                tokio::task::yield_now().await;
            }
        }
        drop(holder);
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(
            *order.lock().unwrap(),
            vec!["high-1", "high-2", "normal-1", "low-1", "low-2"]
        );
        // With a free slot and nobody waiting, a low request goes at once.
        let (permit, waited) = registry
            .acquire_with_priority(&key(), &limits, 1, None, RequestPriority::Low)
            .await
            .unwrap();
        assert!(waited < Duration::from_millis(50));
        drop(permit);
    }

    /// A waiter that gives up leaves the queue, so the one behind it moves
    /// to the head.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_waiter_that_gives_up_unblocks_the_queue() {
        let registry = Arc::new(LimitRegistry::default());
        let short = limits(Some(1), None, None, 60);
        let long = limits(Some(1), None, None, 5_000);
        let (holder, _) = registry.acquire(&key(), &long, 1, None).await.unwrap();
        let r = registry.clone();
        let first = tokio::spawn(async move { r.acquire(&key(), &short, 1, None).await.is_err() });
        while registry.usage("claude")[0].queued < 1 {
            tokio::task::yield_now().await;
        }
        let r = registry.clone();
        let second = tokio::spawn(async move { r.acquire(&key(), &long, 1, None).await.is_ok() });
        assert!(first.await.unwrap(), "the short wait gives up");
        drop(holder);
        assert!(second.await.unwrap(), "the next ticket is served");
    }

    #[test]
    fn validation_and_serde_defaults() {
        let parsed: ProviderLimits = serde_json::from_str(r#"{"rpm": 10}"#).unwrap();
        assert_eq!(parsed.rpm, Some(10));
        assert_eq!(parsed.when_exhausted, LimitAction::Queue);
        assert_eq!(parsed.max_wait_ms, DEFAULT_QUEUE_WAIT_MS);
        assert!(parsed.validate().is_ok());
        assert!(limits(Some(0), None, None, 0).validate().is_err());
        assert!(limits(None, None, None, MAX_QUEUE_WAIT_MS + 1)
            .validate()
            .is_err());
        let failover = ProviderLimits {
            when_exhausted: LimitAction::Failover,
            ..limits(Some(1), None, None, 5_000)
        };
        assert_eq!(failover.max_wait(), Duration::ZERO);
    }

    /// CCS-705 AC (load test): 40 concurrent requests against
    /// `maxConcurrency: 3` never have more than 3 in flight, and every
    /// request that cannot get a slot gives up within its queue bound.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn load_test_respects_concurrency_and_bounds_the_queue_wait() {
        let registry = Arc::new(LimitRegistry::default());
        let in_flight = Arc::new(AtomicU32::new(0));
        let peak = Arc::new(AtomicU32::new(0));
        let max_wait = Duration::from_millis(150);
        let limits = limits(Some(3), None, None, max_wait.as_millis() as u64);
        let mut tasks = Vec::new();
        for _ in 0..40 {
            let registry = registry.clone();
            let in_flight = in_flight.clone();
            let peak = peak.clone();
            let limits = limits.clone();
            tasks.push(tokio::spawn(async move {
                let started = Instant::now();
                match registry.acquire(&key(), &limits, 10, None).await {
                    Ok((permit, waited)) => {
                        let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(40)).await;
                        in_flight.fetch_sub(1, Ordering::SeqCst);
                        drop(permit);
                        assert!(waited <= max_wait + Duration::from_millis(50));
                        true
                    }
                    Err(blocked) => {
                        assert_eq!(blocked.kind, LimitKind::Concurrency);
                        let elapsed = started.elapsed();
                        assert!(elapsed >= max_wait, "waited {elapsed:?}");
                        assert!(
                            elapsed <= max_wait + Duration::from_millis(100),
                            "queue wait bounded: {elapsed:?}"
                        );
                        false
                    }
                }
            }));
        }
        let mut served = 0;
        for t in tasks {
            if t.await.unwrap() {
                served += 1;
            }
        }
        assert!(peak.load(Ordering::SeqCst) <= 3, "peak {peak:?}");
        assert_eq!(peak.load(Ordering::SeqCst), 3, "the limit is used");
        // 150 ms of queueing at 3 × 40 ms per request serves more than the
        // first three, but not all forty.
        assert!(served > 3 && served < 40, "served {served}");
        let usage = registry.usage("claude");
        assert_eq!(usage[0].in_flight, 0, "every slot released");
        assert!(usage[0].peak_in_flight <= 3);
        assert!(usage[0].rejected > 0);
    }

    /// RPM: at most `rpm` requests start per window; a queued request
    /// starts as soon as the oldest leaves the window.
    #[tokio::test]
    async fn rpm_window_limits_request_starts() {
        let registry = Arc::new(LimitRegistry::with_window(Duration::from_millis(200)));
        let limits = limits(None, Some(5), None, 0);
        let mut ok = 0;
        for _ in 0..20 {
            if registry.try_acquire(&key(), &limits, 1, None).is_ok() {
                ok += 1;
            }
        }
        assert_eq!(ok, 5);
        let blocked = registry.try_acquire(&key(), &limits, 1, None).unwrap_err();
        assert_eq!(blocked.kind, LimitKind::Rpm);
        assert!(blocked.retry_in.unwrap() <= Duration::from_millis(200));

        let queued = self::limits(None, Some(5), None, 1_000);
        let started = Instant::now();
        let (_permit, waited) = registry.acquire(&key(), &queued, 1, None).await.unwrap();
        assert!(waited >= Duration::from_millis(150), "waited {waited:?}");
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    /// TPM: charged with the estimate, corrected with reported usage.
    #[test]
    fn tpm_is_estimated_then_corrected() {
        let registry = Arc::new(LimitRegistry::default());
        let limits = limits(None, None, Some(1_000), 0);
        let _a = registry
            .try_acquire(&key(), &limits, 600, Some("t1".into()))
            .unwrap();
        let blocked = registry
            .try_acquire(&key(), &limits, 600, Some("t2".into()))
            .unwrap_err();
        assert_eq!(blocked.kind, LimitKind::Tpm);
        assert_eq!(blocked.detail, "tpm 600+600/1000");

        // The upstream reported 200 tokens for t1: room for another.
        registry.correct(&key(), "t1", 200);
        assert_eq!(registry.usage("claude")[0].tokens_last_minute, 200);
        let ratio = registry.usage("claude")[0].estimate_ratio;
        assert!(ratio < 1.0, "estimates scale down: {ratio}");
        assert!(registry
            .try_acquire(&key(), &limits, 600, Some("t2".into()))
            .is_ok());
        assert!(registry.estimate(&key(), 600) < 600);
    }

    #[test]
    fn empty_window_admits_an_oversized_request() {
        let registry = Arc::new(LimitRegistry::default());
        let limits = limits(None, None, Some(100), 0);
        assert!(registry.try_acquire(&key(), &limits, 5_000, None).is_ok());
        assert!(registry.try_acquire(&key(), &limits, 1, None).is_err());
    }

    #[test]
    fn permit_drop_releases_concurrency() {
        let registry = Arc::new(LimitRegistry::default());
        let limits = limits(Some(1), None, None, 0);
        let permit = registry.try_acquire(&key(), &limits, 1, None).unwrap();
        assert!(registry.try_acquire(&key(), &limits, 1, None).is_err());
        drop(permit);
        assert!(registry.try_acquire(&key(), &limits, 1, None).is_ok());
    }
}

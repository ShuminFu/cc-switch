//! Connection caps of the accept loop (CCS-912).
//!
//! A global cap on open connections, and a per-peer cap for callers on
//! other machines (loopback callers share one address, so only the global
//! cap applies to them). HTTP/1.1 serves one request at a time per
//! connection, so this also bounds the requests in flight. A connection
//! beyond a cap is closed right after it was accepted.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// Open connections at once, all peers together.
pub const MAX_CONNECTIONS: usize = 1024;
/// Open connections at once from one non-loopback peer.
pub const MAX_CONNECTIONS_PER_PEER: usize = 64;

/// Why a connection was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Global,
    PerPeer,
}

#[derive(Debug)]
pub struct ConnectionLimiter {
    global: Arc<tokio::sync::Semaphore>,
    per_peer_max: usize,
    per_peer: Mutex<HashMap<IpAddr, usize>>,
}

/// An open connection; frees its slots when dropped.
#[derive(Debug)]
pub struct ConnectionPermit {
    _global: tokio::sync::OwnedSemaphorePermit,
    limiter: Arc<ConnectionLimiter>,
    peer: Option<IpAddr>,
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        if let Some(ip) = self.peer {
            let mut map = self.limiter.lock();
            if let Some(count) = map.get_mut(&ip) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    map.remove(&ip);
                }
            }
        }
    }
}

impl Default for ConnectionLimiter {
    fn default() -> Self {
        Self::new(MAX_CONNECTIONS, MAX_CONNECTIONS_PER_PEER)
    }
}

impl ConnectionLimiter {
    pub fn new(global: usize, per_peer: usize) -> Self {
        Self {
            global: Arc::new(tokio::sync::Semaphore::new(global)),
            per_peer_max: per_peer,
            per_peer: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, usize>> {
        self.per_peer.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes a slot for a connection from `ip`, or says which cap is full.
    pub fn try_acquire(self: &Arc<Self>, ip: IpAddr) -> Result<ConnectionPermit, Refused> {
        let global = self
            .global
            .clone()
            .try_acquire_owned()
            .map_err(|_| Refused::Global)?;
        let peer = if ip.is_loopback() {
            None
        } else {
            let mut map = self.lock();
            let count = map.entry(ip).or_insert(0);
            if *count >= self.per_peer_max {
                return Err(Refused::PerPeer);
            }
            *count += 1;
            Some(ip)
        };
        Ok(ConnectionPermit {
            _global: global,
            limiter: self.clone(),
            peer,
        })
    }

    /// Connections from `ip` now open (non-loopback peers only).
    #[cfg(test)]
    pub fn open_from(&self, ip: IpAddr) -> usize {
        self.lock().get(&ip).copied().unwrap_or(0)
    }
}

/// Whether a refused connection gets a log line: at most one per
/// [`REFUSAL_LOG_INTERVAL_SECS`], so a flood cannot flood the log.
pub fn should_log_refusal() -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = LAST.load(Ordering::Relaxed);
    now.saturating_sub(last) >= REFUSAL_LOG_INTERVAL_SECS
        && LAST
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
}

const REFUSAL_LOG_INTERVAL_SECS: u64 = 30;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_are_enforced_and_released() {
        let limiter = Arc::new(ConnectionLimiter::new(3, 2));
        let lan: IpAddr = "192.168.1.9".parse().unwrap();
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let a = limiter.try_acquire(lan).unwrap();
        let _b = limiter.try_acquire(lan).unwrap();
        assert_eq!(limiter.try_acquire(lan).unwrap_err(), Refused::PerPeer);
        let _c = limiter.try_acquire(local).unwrap();
        assert_eq!(limiter.try_acquire(local).unwrap_err(), Refused::Global);
        drop(a);
        assert_eq!(limiter.open_from(lan), 1);
        let _d = limiter.try_acquire(lan).unwrap();
        assert_eq!(limiter.open_from(lan), 2);
    }
}

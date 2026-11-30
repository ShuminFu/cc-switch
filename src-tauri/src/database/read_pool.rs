//! Read-only WAL connections for dashboard queries (CCS-512).
//!
//! The main [`super::Database::conn`] serializes every statement. Usage
//! dashboards run aggregations over a year of request logs; on the main
//! connection they hold its mutex for the whole query and every proxied
//! request that needs the database waits behind them. In WAL mode a reader
//! never blocks the writer (and vice versa), so heavy read-only queries go
//! through a small pool of read-only connections instead.

use rusqlite::{Connection, OpenFlags};
use std::ops::Deref;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Connections in the pool: dashboards issue a handful of queries at once.
pub(crate) const DEFAULT_SIZE: usize = 3;

pub(crate) struct ReadPool {
    conns: Vec<Mutex<Connection>>,
    next: AtomicUsize,
}

impl ReadPool {
    /// Opens `size` read-only connections to the database file at `path`.
    pub(crate) fn open(path: &Path, size: usize) -> Result<Self, rusqlite::Error> {
        let mut conns = Vec::with_capacity(size.max(1));
        for _ in 0..size.max(1) {
            let conn = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX
                    | OpenFlags::SQLITE_OPEN_URI,
            )?;
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            conns.push(Mutex::new(conn));
        }
        Ok(Self {
            conns,
            next: AtomicUsize::new(0),
        })
    }

    /// A free connection, or — when all are busy — the next one in turn.
    pub(crate) fn acquire(&self) -> MutexGuard<'_, Connection> {
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        let n = self.conns.len();
        for i in 0..n {
            if let Ok(guard) = self.conns[(start + i) % n].try_lock() {
                return guard;
            }
        }
        self.conns[start % n]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub(crate) fn size(&self) -> usize {
        self.conns.len()
    }
}

/// A connection for a read-only query: pooled, or the main connection when
/// the database has no pool (in-memory databases).
pub(crate) enum ReadConn<'a> {
    Pooled(MutexGuard<'a, Connection>),
    Main(MutexGuard<'a, Connection>),
}

impl Deref for ReadConn<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        match self {
            Self::Pooled(c) | Self::Main(c) => c,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::database::Database;
    use std::sync::mpsc;
    use std::time::Duration;

    /// CCS-512: a dashboard query runs on the read pool while the main
    /// connection is busy (held for the whole test by another thread).
    #[test]
    #[serial_test::serial]
    fn dashboard_query_does_not_wait_for_the_main_connection() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let db = std::sync::Arc::new(Database::init().unwrap());
        assert_eq!(
            db.read_pool.as_ref().map(|p| p.size()),
            Some(super::DEFAULT_SIZE)
        );
        {
            let conn = db.conn.lock().unwrap();
            for i in 0..2_000 {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, total_cost_usd, created_at, latency_ms, status_code, input_tokens)
                     VALUES (?1, 'p', 'claude', 'model-a', '0.01', ?2, 1, 200, 1)",
                    rusqlite::params![format!("r{i}"), 1_700_000_000 + i],
                )
                .unwrap();
            }
        }

        let (locked_tx, locked_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let holder = {
            let db = db.clone();
            std::thread::spawn(move || {
                let _guard = db.conn.lock().unwrap();
                locked_tx.send(()).unwrap();
                let _ = release_rx.recv_timeout(Duration::from_secs(10));
            })
        };
        locked_rx.recv().unwrap();

        let (done_tx, done_rx) = mpsc::channel();
        {
            let db = db.clone();
            std::thread::spawn(move || {
                let summary = db.get_usage_summary(None, None, None, None, None);
                done_tx.send(summary.map(|s| s.total_requests)).unwrap();
            });
        }
        let result = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("dashboard query must not wait for the main connection");
        assert_eq!(result.unwrap(), 2_000);

        release_tx.send(()).unwrap();
        holder.join().unwrap();
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}

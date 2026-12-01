//! FIX-04 / PERF-03: connection topology for the shared SQLite database.
//!
//! - **Writer**: the existing `Mutex<Connection>` on [`Database`]. Every write
//!   (and anything that needs read-your-writes inside one call) goes through it.
//! - **Readers**: an `r2d2` pool of read-only connections, used for the proxy
//!   hot-path lookups and heavy usage-statistics queries. Under WAL, readers
//!   never block the writer and vice versa, so a 90-day usage report no longer
//!   stalls proxied requests behind the writer mutex.
//! - **Usage-log writer**: a dedicated thread with its own write connection.
//!   Request logs are pushed onto a bounded channel and flushed in a single
//!   transaction every 250 ms or 100 rows, instead of one locked INSERT per
//!   proxied request.
//!
//! The pool and the background writer are only enabled for an on-disk database
//! in WAL mode. In-memory databases (tests) and rollback-journal databases
//! (custom config directories on network/cloud drives) keep the single-connection
//! behaviour, so semantics there are unchanged.

use super::Database;
use crate::error::AppError;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{Connection, OpenFlags};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(crate) type ReaderPool = r2d2::Pool<SqliteConnectionManager>;

/// The writer connection's mutex. PERF-04: counts every acquisition (and,
/// through [`Database::read_conn`], every pooled read) so tests can assert
/// how many database accesses a proxied request costs.
pub(crate) struct ConnMutex {
    inner: Mutex<Connection>,
    accesses: std::sync::atomic::AtomicU64,
}

impl ConnMutex {
    pub(crate) fn new(conn: Connection) -> Self {
        Self {
            inner: Mutex::new(conn),
            accesses: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::LockResult<MutexGuard<'_, Connection>> {
        self.count_access();
        self.inner.lock()
    }

    fn count_access(&self) {
        self.accesses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Number of read-only connections kept by the pool.
const READER_POOL_SIZE: u32 = 4;
/// Flush the usage-log batch at least this often.
pub(crate) const USAGE_FLUSH_INTERVAL: Duration = Duration::from_millis(250);
/// Flush the usage-log batch as soon as it holds this many rows.
pub(crate) const USAGE_FLUSH_ROWS: usize = 100;
/// Bounded queue depth; when full, callers fall back to a synchronous insert
/// so no log row is ever dropped.
const USAGE_QUEUE_CAPACITY: usize = 10_000;

/// A connection usable for read-only queries: either pooled, or the writer
/// connection when no pool is configured.
pub(crate) enum ReadConn<'a> {
    Pooled(Box<r2d2::PooledConnection<SqliteConnectionManager>>),
    Writer(MutexGuard<'a, Connection>),
}

impl Deref for ReadConn<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        match self {
            ReadConn::Pooled(c) => c,
            ReadConn::Writer(g) => g,
        }
    }
}

pub(crate) fn build_reader_pool(path: &Path) -> Result<ReaderPool, AppError> {
    let manager = SqliteConnectionManager::file(path)
        .with_flags(OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .with_init(|c| {
            c.busy_timeout(Duration::from_secs(5))?;
            c.execute_batch("PRAGMA query_only = ON;")
        });
    r2d2::Pool::builder()
        .max_size(READER_POOL_SIZE)
        // Open every reader up front so the first burst of proxied requests
        // does not pay for connection setup.
        .min_idle(Some(READER_POOL_SIZE))
        .connection_timeout(Duration::from_secs(5))
        .build(manager)
        .map_err(|e| AppError::Database(crate::tr!("db.readPoolFailed", e)))
}

/// An owned request-log row, ready to be inserted by any connection.
#[derive(Debug, Clone)]
pub(crate) struct UsageLogRow {
    pub request_id: String,
    pub provider_id: String,
    pub app_type: String,
    pub model: String,
    pub request_model: String,
    pub pricing_model: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_creation_tokens: u32,
    pub input_token_semantics: i64,
    /// REF-07: micro-USD.
    pub input_cost: i64,
    pub output_cost: i64,
    pub cache_read_cost: i64,
    pub cache_creation_cost: i64,
    pub total_cost: i64,
    pub latency_ms: i64,
    pub first_token_ms: Option<i64>,
    pub status_code: i64,
    pub error_message: Option<String>,
    pub session_id: Option<String>,
    pub provider_type: Option<String>,
    pub is_streaming: bool,
    pub cost_multiplier: String,
    pub created_at: i64,
}

impl UsageLogRow {
    pub(crate) fn insert(&self, conn: &Connection) -> rusqlite::Result<usize> {
        conn.prepare_cached(
            "INSERT OR REPLACE INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, pricing_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_token_semantics,
                input_cost_micros, output_cost_micros, cache_read_cost_micros, cache_creation_cost_micros, total_cost_micros,
                latency_ms, first_token_ms, status_code, error_message, session_id,
                provider_type, is_streaming, cost_multiplier, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        )?
        .execute(rusqlite::params![
            self.request_id,
            self.provider_id,
            self.app_type,
            self.model,
            self.request_model,
            self.pricing_model,
            self.input_tokens,
            self.output_tokens,
            self.cache_read_tokens,
            self.cache_creation_tokens,
            self.input_token_semantics,
            self.input_cost,
            self.output_cost,
            self.cache_read_cost,
            self.cache_creation_cost,
            self.total_cost,
            self.latency_ms,
            self.first_token_ms,
            self.status_code,
            self.error_message,
            self.session_id,
            self.provider_type,
            self.is_streaming as i64,
            self.cost_multiplier,
            self.created_at,
        ])
    }
}

enum UsageMsg {
    Row(Box<UsageLogRow>),
    /// Flush everything queued so far, then acknowledge.
    Flush(SyncSender<()>),
}

/// Background batched writer for `proxy_request_logs`.
pub(crate) struct UsageLogWriter {
    tx: Mutex<Option<SyncSender<UsageMsg>>>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl UsageLogWriter {
    pub(crate) fn start(path: PathBuf) -> Result<Self, AppError> {
        let conn = Connection::open(&path).map_err(|e| AppError::Database(e.to_string()))?;
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let (tx, rx) = mpsc::sync_channel::<UsageMsg>(USAGE_QUEUE_CAPACITY);
        let handle = std::thread::Builder::new()
            .name("usage-log-writer".to_string())
            .spawn(move || run_writer(conn, rx))
            .map_err(|e| AppError::Database(crate::tr!("db.logWriterSpawnFailed", e)))?;
        Ok(Self {
            tx: Mutex::new(Some(tx)),
            handle: Mutex::new(Some(handle)),
        })
    }

    /// Queue a row. Returns the row back if the queue is full or closed so the
    /// caller can insert it synchronously.
    fn try_enqueue(&self, row: UsageLogRow) -> Result<(), Box<UsageLogRow>> {
        let guard = match self.tx.lock() {
            Ok(g) => g,
            Err(_) => return Err(Box::new(row)),
        };
        let Some(tx) = guard.as_ref() else {
            return Err(Box::new(row));
        };
        match tx.try_send(UsageMsg::Row(Box::new(row))) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(UsageMsg::Row(r)))
            | Err(TrySendError::Disconnected(UsageMsg::Row(r))) => Err(r),
            Err(_) => unreachable!("only rows are sent here"),
        }
    }

    /// Block until everything queued before this call is committed.
    pub(crate) fn flush(&self) {
        let tx = match self.tx.lock() {
            Ok(g) => g.clone(),
            Err(_) => return,
        };
        let Some(tx) = tx else { return };
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if tx.send(UsageMsg::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(Duration::from_secs(10));
        }
    }

    /// Flush and stop the writer thread.
    pub(crate) fn shutdown(&self) {
        let tx = self.tx.lock().ok().and_then(|mut g| g.take());
        drop(tx);
        if let Some(handle) = self.handle.lock().ok().and_then(|mut g| g.take()) {
            let _ = handle.join();
        }
    }
}

impl Drop for UsageLogWriter {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn write_batch(conn: &mut Connection, batch: &mut Vec<UsageLogRow>) {
    if batch.is_empty() {
        return;
    }
    let result = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        for row in batch.iter() {
            row.insert(&tx)?;
        }
        tx.commit()
    })();
    match result {
        Ok(()) => crate::usage_events::notify_log_recorded(),
        Err(e) => {
            log::error!("批量写入使用日志失败（{} 行），逐行重试: {e}", batch.len());
            let mut ok = 0usize;
            for row in batch.iter() {
                match row.insert(conn) {
                    Ok(_) => ok += 1,
                    Err(e) => log::error!("写入使用日志失败 ({}): {e}", row.request_id),
                }
            }
            if ok > 0 {
                crate::usage_events::notify_log_recorded();
            }
        }
    }
    batch.clear();
}

fn run_writer(mut conn: Connection, rx: Receiver<UsageMsg>) {
    let mut batch: Vec<UsageLogRow> = Vec::with_capacity(USAGE_FLUSH_ROWS);
    let mut deadline: Option<Instant> = None;
    loop {
        let timeout = deadline
            .map(|d| d.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_secs(3600));
        match rx.recv_timeout(timeout) {
            Ok(UsageMsg::Row(row)) => {
                if batch.is_empty() {
                    deadline = Some(Instant::now() + USAGE_FLUSH_INTERVAL);
                }
                batch.push(*row);
                if batch.len() >= USAGE_FLUSH_ROWS {
                    write_batch(&mut conn, &mut batch);
                    deadline = None;
                }
            }
            Ok(UsageMsg::Flush(ack)) => {
                write_batch(&mut conn, &mut batch);
                deadline = None;
                let _ = ack.send(());
            }
            Err(RecvTimeoutError::Timeout) => {
                write_batch(&mut conn, &mut batch);
                deadline = None;
            }
            Err(RecvTimeoutError::Disconnected) => {
                write_batch(&mut conn, &mut batch);
                return;
            }
        }
    }
}

impl Database {
    /// Connection for read-only queries (pooled when available).
    pub(crate) fn read_conn(&self) -> Result<ReadConn<'_>, AppError> {
        if let Some(pool) = &self.readers {
            match pool.get() {
                Ok(c) => {
                    self.conn.count_access();
                    return Ok(ReadConn::Pooled(Box::new(c)));
                }
                Err(e) => log::warn!("只读连接池获取失败，回退到写连接: {e}"),
            }
        }
        self.conn
            .lock()
            .map(ReadConn::Writer)
            .map_err(|e| AppError::Database(format!("Mutex lock failed: {e}")))
    }

    /// PERF-04: database accesses (writer-lock acquisitions and pooled reads)
    /// since this database was opened.
    #[cfg(test)]
    pub(crate) fn access_count(&self) -> u64 {
        self.conn
            .accesses
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether reads are served by a separate pool (WAL on-disk database).
    #[cfg(test)]
    pub(crate) fn has_reader_pool(&self) -> bool {
        self.readers.is_some()
    }

    /// Record a request log: batched in the background when available,
    /// otherwise inserted synchronously through the writer connection.
    pub(crate) fn record_usage_log(&self, row: UsageLogRow) -> Result<(), AppError> {
        // FEAT-11: count the cost into cached provider spend while holding the
        // spend lock until the row is queued or written (see `SpendGuard`).
        let mut spend = self.hot.lock_spend();
        spend.add(&row.app_type, &row.provider_id, row.total_cost);
        let row = match &self.usage_writer {
            Some(writer) => match writer.try_enqueue(row) {
                Ok(()) => return Ok(()),
                Err(row) => *row,
            },
            None => row,
        };
        let conn = super::lock_conn!(self.conn);
        row.insert(&conn)
            .map_err(|e| AppError::Database(crate::tr!("db.logRequestFailed", e)))?;
        crate::usage_events::notify_log_recorded();
        Ok(())
    }

    /// Commit every queued usage-log row (no-op without a background writer).
    pub fn flush_usage_logs(&self) {
        if let Some(writer) = &self.usage_writer {
            writer.flush();
        }
    }

    /// Run a blocking database closure off the async runtime's worker threads.
    pub(crate) async fn run_blocking<T, F>(self: &std::sync::Arc<Self>, f: F) -> Result<T, AppError>
    where
        T: Send + 'static,
        F: FnOnce(&Database) -> Result<T, AppError> + Send + 'static,
    {
        let db = std::sync::Arc::clone(self);
        match tokio::runtime::Handle::try_current() {
            Ok(_) => tokio::task::spawn_blocking(move || f(&db))
                .await
                .map_err(|e| AppError::Database(crate::tr!("db.taskFailed", e)))?,
            Err(_) => f(&db),
        }
    }
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;

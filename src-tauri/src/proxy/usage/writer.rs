//! The proxy's single database writer (CCS-512).
//!
//! Usage rows, error rows and `provider_health` updates are sent to one
//! dedicated thread instead of each request taking the database mutex on the
//! blocking pool. The thread drains whatever is queued (up to
//! [`MAX_BATCH`]), prices the usage rows, and writes the whole batch in one
//! transaction — one lock acquisition and one fsync for a burst of requests.
//!
//! Calls made on this thread are excluded from the request-path database
//! call counter ([`crate::database::DbConn::calls`]).

use super::logger::{insert_request_log, RequestLog, UsageLogger};
use super::parser::TokenUsage;
use crate::database::Database;
use rust_decimal::Decimal;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use tokio::sync::oneshot;

/// Most operations written in one transaction.
const MAX_BATCH: usize = 256;

/// A priced usage row to write.
pub(crate) struct UsageWrite {
    pub request_id: String,
    pub provider_id: String,
    pub app_type: String,
    pub model: String,
    pub request_model: String,
    pub pricing_model: String,
    pub usage: TokenUsage,
    pub multiplier: Decimal,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub status_code: u16,
    pub session_id: Option<String>,
    pub is_streaming: bool,
    /// Inbound API key of the request (CCS-711), stored on the row.
    pub inbound_key_id: Option<String>,
    /// Whether the row is stored. With request logging off the row is still
    /// priced and its `on_written` hook still runs (CCS-902), but nothing is
    /// written to the database.
    pub persist: bool,
}

/// Called with the priced row: after its batch committed, or right after
/// pricing when the row is not persisted (spend counters, latency tracking).
pub(crate) type OnWritten = Box<dyn FnOnce(&RequestLog) + Send>;

/// Health update of one provider (see `upsert_provider_health`).
pub(crate) struct HealthWrite {
    pub provider_id: String,
    pub app_type: String,
    pub success: bool,
    pub error_msg: Option<String>,
    pub failure_threshold: u32,
}

enum Op {
    Usage {
        row: Box<UsageWrite>,
        trace_id: Option<String>,
        on_written: Option<OnWritten>,
        ack: Option<oneshot::Sender<()>>,
    },
    Log {
        row: Box<RequestLog>,
        trace_id: Option<String>,
        inbound_key_id: Option<String>,
        ack: Option<oneshot::Sender<()>>,
    },
    Health {
        row: HealthWrite,
        ack: Option<oneshot::Sender<()>>,
    },
    #[cfg_attr(not(test), allow(dead_code))]
    Flush(oneshot::Sender<()>),
}

/// Handle to the writer thread; the thread ends when the last handle drops.
#[derive(Clone)]
pub(crate) struct DbWriter {
    tx: mpsc::Sender<Op>,
    rows_written: Arc<AtomicU64>,
}

impl DbWriter {
    pub(crate) fn spawn(db: Arc<Database>) -> Self {
        let (tx, rx) = mpsc::channel::<Op>();
        let rows_written = Arc::new(AtomicU64::new(0));
        let counter = rows_written.clone();
        let spawned = std::thread::Builder::new()
            .name("cc-switch-db-writer".into())
            .spawn(move || run(db, rx, counter));
        if let Err(e) = spawned {
            log::error!("[USG-004] 无法启动数据库写入线程: {e}");
        }
        Self { tx, rows_written }
    }

    /// Request-log rows committed since start.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn rows_written(&self) -> u64 {
        self.rows_written.load(Ordering::Acquire)
    }

    fn send(&self, op: Op) {
        if self.tx.send(op).is_err() {
            log::warn!("[USG-004] 数据库写入线程已退出，丢弃一次写入");
        }
    }

    /// Queues a usage row; `on_written` runs after it committed. The future
    /// resolves once the row is stored.
    pub(crate) fn usage(
        &self,
        row: UsageWrite,
        on_written: Option<OnWritten>,
    ) -> oneshot::Receiver<()> {
        let (ack, done) = oneshot::channel();
        self.send(Op::Usage {
            row: Box::new(row),
            trace_id: crate::proxy::trace::current(),
            on_written,
            ack: Some(ack),
        });
        done
    }

    /// Queues an already-built row (error rows) of a request made with
    /// `inbound_key_id` (CCS-711), if any.
    pub(crate) fn log(
        &self,
        row: RequestLog,
        inbound_key_id: Option<String>,
    ) -> oneshot::Receiver<()> {
        let (ack, done) = oneshot::channel();
        self.send(Op::Log {
            row: Box::new(row),
            trace_id: crate::proxy::trace::current(),
            inbound_key_id,
            ack: Some(ack),
        });
        done
    }

    /// Queues a health update.
    pub(crate) fn health(&self, row: HealthWrite) -> oneshot::Receiver<()> {
        let (ack, done) = oneshot::channel();
        self.send(Op::Health {
            row,
            ack: Some(ack),
        });
        done
    }

    /// Resolves once everything queued before it is written.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) async fn flush(&self) {
        let (ack, done) = oneshot::channel();
        self.send(Op::Flush(ack));
        let _ = done.await;
    }
}

fn run(db: Arc<Database>, rx: mpsc::Receiver<Op>, rows_written: Arc<AtomicU64>) {
    crate::database::mark_thread_uncounted();
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        while batch.len() < MAX_BATCH {
            match rx.try_recv() {
                Ok(op) => batch.push(op),
                Err(_) => break,
            }
        }
        let stored = write_batch(&db, batch);
        rows_written.fetch_add(stored, Ordering::AcqRel);
    }
}

struct Pending {
    log: RequestLog,
    trace_id: Option<String>,
    inbound_key_id: Option<String>,
    on_written: Option<OnWritten>,
    persist: bool,
}

/// Writes one batch; returns the number of request-log rows stored.
fn write_batch(db: &Database, batch: Vec<Op>) -> u64 {
    let logger = UsageLogger::new(db);
    let mut rows: Vec<Pending> = Vec::new();
    let mut health: Vec<HealthWrite> = Vec::new();
    let mut acks: Vec<oneshot::Sender<()>> = Vec::new();

    // Phase 1: price the usage rows (model pricing lookups, outside the
    // write transaction).
    for op in batch {
        match op {
            Op::Usage {
                row,
                trace_id,
                on_written,
                ack,
            } => {
                let row = *row;
                let inbound_key_id = row.inbound_key_id.clone();
                let persist = row.persist;
                let priced = crate::proxy::trace::sync_scope(trace_id.clone(), || {
                    logger.calculated_log(
                        row.request_id,
                        row.provider_id,
                        row.app_type,
                        row.model,
                        row.request_model,
                        row.pricing_model,
                        row.usage,
                        row.multiplier,
                        row.latency_ms,
                        row.first_token_ms,
                        row.status_code,
                        row.session_id,
                        None,
                        row.is_streaming,
                    )
                });
                match priced {
                    Ok(log) => rows.push(Pending {
                        log,
                        trace_id,
                        inbound_key_id,
                        on_written,
                        persist,
                    }),
                    Err(e) => log::warn!("[USG-001] 记录使用量失败: {e}"),
                }
                acks.extend(ack);
            }
            Op::Log {
                row,
                trace_id,
                inbound_key_id,
                ack,
            } => {
                rows.push(Pending {
                    log: *row,
                    trace_id,
                    inbound_key_id,
                    on_written: None,
                    persist: true,
                });
                acks.extend(ack);
            }
            Op::Health { row, ack } => {
                health.push(row);
                acks.extend(ack);
            }
            Op::Flush(ack) => acks.push(ack),
        }
    }

    // Phase 2: one transaction for the whole batch.
    let mut stored = vec![false; rows.len()];
    if rows.iter().any(|p| p.persist) || !health.is_empty() {
        match db.conn.lock() {
            Ok(mut conn) => match conn.transaction() {
                Ok(tx) => {
                    for (i, pending) in rows.iter().enumerate() {
                        if !pending.persist {
                            continue;
                        }
                        let result =
                            crate::proxy::trace::sync_scope(pending.trace_id.clone(), || {
                                // CCS-711: the row carries the request's inbound key.
                                crate::proxy::inbound_keys::sync_scope(
                                    pending.inbound_key_id.clone(),
                                    || insert_request_log(&tx, &pending.log),
                                )
                            });
                        match result {
                            Ok(()) => stored[i] = true,
                            Err(e) => log::warn!("[USG-001] 记录使用量失败: {e}"),
                        }
                    }
                    for h in &health {
                        if let Err(e) = crate::database::upsert_provider_health(
                            &tx,
                            &h.provider_id,
                            &h.app_type,
                            h.success,
                            h.error_msg.clone(),
                            h.failure_threshold,
                        ) {
                            log::warn!("[USG-004] 更新供应商健康状态失败: {e}");
                        }
                    }
                    if let Err(e) = tx.commit() {
                        log::warn!("[USG-004] 批量写入提交失败: {e}");
                        stored.iter_mut().for_each(|s| *s = false);
                    }
                }
                Err(e) => log::warn!("[USG-004] 无法开始批量写入事务: {e}"),
            },
            Err(e) => log::warn!("[USG-004] 数据库锁获取失败: {e}"),
        }
    }

    if stored.iter().any(|s| *s) {
        crate::usage_events::notify_log_recorded();
    }
    if !health.is_empty() {
        // CCS-527: let the UI refresh health instead of polling it.
        crate::ui_events::emit_provider_health_changed();
    }
    let count = stored.iter().filter(|s| **s).count() as u64;
    for (pending, ok) in rows.into_iter().zip(stored) {
        // CCS-902: an unpersisted row is accounted for all the same.
        if let (true, Some(callback)) = (ok || !pending.persist, pending.on_written) {
            callback(&pending.log);
        }
    }
    for ack in acks {
        let _ = ack.send(());
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn row(id: &str) -> UsageWrite {
        UsageWrite {
            request_id: id.to_string(),
            provider_id: "p".into(),
            app_type: "claude".into(),
            model: "model-a".into(),
            request_model: "model-a".into(),
            pricing_model: "model-a".into(),
            usage: TokenUsage {
                input_tokens: 10,
                output_tokens: 5,
                ..Default::default()
            },
            multiplier: Decimal::ONE,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            session_id: None,
            is_streaming: false,
            inbound_key_id: None,
            persist: true,
        }
    }

    /// CCS-902: a row that is not persisted is still priced and its hook
    /// runs, but nothing reaches the database.
    #[tokio::test]
    async fn unpersisted_rows_are_priced_and_accounted_but_not_stored() {
        let db = Arc::new(Database::memory().unwrap());
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                     input_cost_per_million, output_cost_per_million,
                     cache_read_cost_per_million, cache_creation_cost_per_million)
                 VALUES ('model-a', 'A', '1000', '1000', '0', '0')",
                [],
            )
            .unwrap();
        let writer = DbWriter::spawn(db.clone());
        let cost = Arc::new(Mutex::new(None));
        let seen = cost.clone();
        let mut unpersisted = row("req-off");
        unpersisted.persist = false;
        writer
            .usage(
                unpersisted,
                Some(Box::new(move |log| {
                    *seen.lock().unwrap() = log.cost.as_ref().map(|c| c.total_cost);
                })),
            )
            .await
            .unwrap();
        // 10 input + 5 output tokens at $1000 / M each.
        assert_eq!(*cost.lock().unwrap(), Some(Decimal::new(15, 3)));
        let count: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        assert_eq!(writer.rows_written(), 0);
    }

    #[tokio::test]
    async fn writes_a_burst_of_rows_and_runs_callbacks_after_commit() {
        let db = Arc::new(Database::memory().unwrap());
        db.save_provider(
            "claude",
            &crate::provider::Provider::with_id(
                "p".into(),
                "P".into(),
                serde_json::json!({}),
                None,
            ),
        )
        .unwrap();
        let writer = DbWriter::spawn(db.clone());
        let written = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut acks = Vec::new();
        for i in 0..50 {
            let written = written.clone();
            acks.push(writer.usage(
                row(&format!("req-{i}")),
                Some(Box::new(move |_| {
                    written.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                })),
            ));
        }
        acks.push(writer.health(HealthWrite {
            provider_id: "p".into(),
            app_type: "claude".into(),
            success: false,
            error_msg: Some("boom".into()),
            failure_threshold: 1,
        }));
        for ack in acks {
            ack.await.unwrap();
        }
        let count: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 50);
        assert_eq!(written.load(std::sync::atomic::Ordering::Relaxed), 50);
        let health = db.get_provider_health("p", "claude").await.unwrap();
        assert!(!health.is_healthy);
    }

    #[tokio::test]
    async fn writer_calls_are_not_counted_as_request_path_calls() {
        let db = Arc::new(Database::memory().unwrap());
        let writer = DbWriter::spawn(db.clone());
        let before = db.conn.calls();
        writer.usage(row("req-x"), None).await.unwrap();
        writer.flush().await;
        assert_eq!(db.conn.calls(), before);
    }
}

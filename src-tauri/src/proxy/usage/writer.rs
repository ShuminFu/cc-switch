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
//!
//! CCS-1013: the queue is bounded ([`QUEUE_CAPACITY`]). While something
//! holds the database connection (a restore, a migration) and the queue
//! fills, health updates are dropped first (from three quarters full on)
//! and usage writers wait asynchronously for room instead of piling rows up
//! in memory. The depth is exported as `ccswitch_writer_queue_depth`.

use super::logger::{insert_request_log_from, RequestLog, UsageLogger};
use super::parser::TokenUsage;
use crate::database::Database;
use rust_decimal::Decimal;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// Most operations written in one transaction.
const MAX_BATCH: usize = 256;

/// Operations queued at most (CCS-1013).
pub(crate) const QUEUE_CAPACITY: usize = 4096;

/// `data_source` of proxied requests.
pub(crate) const DATA_SOURCE_PROXY: &str = "proxy";
/// `data_source` of shadow mirrors (CCS-1010): counted in budgets, hidden
/// from the usage dashboards.
pub(crate) const DATA_SOURCE_SHADOW: &str = "shadow";

/// Operations queued across every writer (the exported gauge).
static QUEUE_DEPTH: AtomicUsize = AtomicUsize::new(0);
/// Health updates dropped because the queue was (nearly) full.
static DROPPED_HEALTH: AtomicU64 = AtomicU64::new(0);
/// Batches committed (CCS-1007): bumped while the writer still holds the
/// connection, so a reader holding that connection sees exactly the rows of
/// batches up to the value it reads.
static COMMITTED_BATCHES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The committed batch whose callbacks are running on this thread;
    /// `None` for rows that were not stored.
    static CALLBACK_BATCH: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Operations waiting in the writer queues (`ccswitch_writer_queue_depth`).
pub(crate) fn queue_depth() -> usize {
    QUEUE_DEPTH.load(Ordering::Relaxed)
}

/// Health updates dropped under backpressure since start.
pub(crate) fn dropped_health_writes() -> u64 {
    DROPPED_HEALTH.load(Ordering::Relaxed)
}

/// Batches committed since start. Read it while holding the main
/// connection: every row of a batch up to this number is then visible, and
/// none of a later one.
pub(crate) fn committed_batches() -> u64 {
    COMMITTED_BATCHES.load(Ordering::Acquire)
}

/// Inside an [`OnWritten`] callback: the committed batch of the stored row
/// (`None` when the row was not stored). Spend counters seeded from the
/// database at batch `n` skip callbacks of batches up to `n` (CCS-1007).
pub(crate) fn current_batch() -> Option<u64> {
    CALLBACK_BATCH.with(Cell::get)
}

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
    /// `data_source` of the row ([`DATA_SOURCE_PROXY`] or
    /// [`DATA_SOURCE_SHADOW`]).
    pub data_source: &'static str,
}

/// Called with the priced row: after its batch committed, or right after
/// pricing when the row is not persisted (spend counters, latency tracking).
pub(crate) type OnWritten = Box<dyn FnOnce(&RequestLog) + Send>;

/// The routing explanation of one request (CCS-1306), stored by trace id
/// so the request-log detail can show it after a restart.
pub(crate) struct RoutingWrite {
    pub trace_id: String,
    pub app_type: String,
    pub provider_id: Option<String>,
    pub explanation: String,
    pub created_at: i64,
}

/// Longest stored explanation (bytes); longer ones are cut at a character
/// boundary and end with an ellipsis.
pub(crate) const MAX_EXPLANATION_BYTES: usize = 1024;

/// `text` cut to at most [`MAX_EXPLANATION_BYTES`] bytes.
pub(crate) fn clamp_explanation(text: &str) -> String {
    if text.len() <= MAX_EXPLANATION_BYTES {
        return text.to_string();
    }
    let ellipsis = "…";
    let mut end = MAX_EXPLANATION_BYTES - ellipsis.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ellipsis}", &text[..end])
}

/// Shadow-sample writes (CCS-1310).
pub(crate) enum ShadowOp {
    Insert(crate::database::shadow_samples::ShadowRow),
    /// Forget an app's samples of one candidate (a deleted provider).
    Forget {
        app: String,
        candidate: String,
    },
}

/// Shadow inserts between two retention passes.
const SHADOW_PRUNE_EVERY: u64 = 500;
static SHADOW_INSERTS: AtomicU64 = AtomicU64::new(0);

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
        ack: Option<oneshot::Sender<()>>,
    },
    Health {
        row: HealthWrite,
        ack: Option<oneshot::Sender<()>>,
    },
    Routing(Box<RoutingWrite>),
    /// A shadow sample to store, or samples to forget (CCS-1310).
    Shadow(Box<ShadowOp>),
    #[cfg_attr(not(test), allow(dead_code))]
    Flush(oneshot::Sender<()>),
}

/// Handle to the writer thread; the thread ends when the last handle drops.
#[derive(Clone)]
pub(crate) struct DbWriter {
    tx: mpsc::SyncSender<Op>,
    rows_written: Arc<AtomicU64>,
    /// Operations queued for this writer: slots reserved before sending
    /// and freed as the writer thread receives each one. It is the
    /// admission bound itself, so it never exceeds `capacity`.
    depth: Arc<AtomicUsize>,
    capacity: usize,
}

/// Why an operation was not queued.
enum Enqueue {
    Full(Op),
    Closed,
}

impl DbWriter {
    pub(crate) fn spawn(db: Arc<Database>) -> Self {
        Self::spawn_with_capacity(db, QUEUE_CAPACITY)
    }

    pub(crate) fn spawn_with_capacity(db: Arc<Database>, capacity: usize) -> Self {
        let capacity = capacity.max(1);
        let (tx, rx) = mpsc::sync_channel::<Op>(capacity);
        let rows_written = Arc::new(AtomicU64::new(0));
        let depth = Arc::new(AtomicUsize::new(0));
        let counter = rows_written.clone();
        let queued = depth.clone();
        let spawned = std::thread::Builder::new()
            .name("cc-switch-db-writer".into())
            .spawn(move || run(db, rx, counter, queued));
        if let Err(e) = spawned {
            log::error!("[USG-004] 无法启动数据库写入线程: {e}");
        }
        Self {
            tx,
            rows_written,
            depth,
            capacity,
        }
    }

    /// Operations queued for this writer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn depth(&self) -> usize {
        self.depth.load(Ordering::Relaxed)
    }

    fn try_enqueue(&self, op: Op) -> Result<(), Enqueue> {
        // Reserve a slot first (CCS-1013). Every operation in the channel
        // holds a reservation, so a successful reservation always finds
        // room, and the depth never reads above the capacity (counting
        // first and uncounting on `Full` let concurrent senders push the
        // gauge past it).
        // The global gauge goes up first and down last, so it never reads
        // below this writer's depth.
        QUEUE_DEPTH.fetch_add(1, Ordering::Relaxed);
        let capacity = self.capacity;
        if self
            .depth
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |d| {
                (d < capacity).then_some(d + 1)
            })
            .is_err()
        {
            QUEUE_DEPTH.fetch_sub(1, Ordering::Relaxed);
            return Err(Enqueue::Full(op));
        }
        match self.tx.try_send(op) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.depth.fetch_sub(1, Ordering::AcqRel);
                QUEUE_DEPTH.fetch_sub(1, Ordering::Relaxed);
                match e {
                    mpsc::TrySendError::Full(op) => Err(Enqueue::Full(op)),
                    mpsc::TrySendError::Disconnected(_) => Err(Enqueue::Closed),
                }
            }
        }
    }

    /// Queues `op`, waiting (without blocking the runtime) while the queue
    /// is full: the backpressure of CCS-1013.
    async fn enqueue(&self, mut op: Op) -> bool {
        let mut wait = Duration::from_millis(1);
        loop {
            match self.try_enqueue(op) {
                Ok(()) => return true,
                Err(Enqueue::Closed) => {
                    log::warn!("[USG-004] 数据库写入线程已退出，丢弃一次写入");
                    return false;
                }
                Err(Enqueue::Full(back)) => {
                    op = back;
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(Duration::from_millis(50));
                }
            }
        }
    }

    /// Request-log rows committed since start.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn rows_written(&self) -> u64 {
        self.rows_written.load(Ordering::Acquire)
    }

    /// Queues a usage row (waiting while the queue is full) and resolves
    /// once it is stored; `on_written` runs after it committed. `Err` when
    /// the writer is gone.
    pub(crate) async fn usage(
        &self,
        row: UsageWrite,
        on_written: Option<OnWritten>,
    ) -> Result<(), oneshot::error::RecvError> {
        let (ack, done) = oneshot::channel();
        // The sender is dropped with the op when the writer is gone.
        self.enqueue(Op::Usage {
            row: Box::new(row),
            trace_id: crate::proxy::trace::current(),
            on_written,
            ack: Some(ack),
        })
        .await;
        done.await
    }

    /// Queues an already-built row (error rows); the row carries its own
    /// inbound key id (CCS-1212).
    pub(crate) fn log(&self, row: RequestLog) -> oneshot::Receiver<()> {
        let (ack, done) = oneshot::channel();
        let op = Op::Log {
            row: Box::new(row),
            trace_id: crate::proxy::trace::current(),
            ack: Some(ack),
        };
        match self.try_enqueue(op) {
            Ok(()) => {}
            Err(Enqueue::Closed) => log::warn!("[USG-004] 数据库写入线程已退出，丢弃一次写入"),
            Err(Enqueue::Full(op)) => match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    let writer = self.clone();
                    handle.spawn(async move {
                        writer.enqueue(op).await;
                    });
                }
                Err(_) => log::warn!("[USG-004] 写入队列已满，丢弃一条错误日志"),
            },
        }
        done
    }

    /// Queues a health update; dropped (and acknowledged at once) when the
    /// queue is three quarters full, so usage rows keep the room.
    pub(crate) fn health(&self, row: HealthWrite) -> oneshot::Receiver<()> {
        let (ack, done) = oneshot::channel();
        let drop_it = |ack: oneshot::Sender<()>| {
            DROPPED_HEALTH.fetch_add(1, Ordering::Relaxed);
            log::debug!("[USG-004] 写入队列繁忙，跳过一次健康状态更新");
            let _ = ack.send(());
        };
        if self.depth() >= self.capacity - self.capacity / 4 {
            drop_it(ack);
            return done;
        }
        match self.try_enqueue(Op::Health {
            row,
            ack: Some(ack),
        }) {
            Ok(()) => {}
            Err(Enqueue::Full(Op::Health { ack: Some(ack), .. })) => drop_it(ack),
            Err(_) => log::warn!("[USG-004] 数据库写入线程已退出，丢弃一次写入"),
        }
        done
    }

    /// Queues a routing explanation (CCS-1306). Like health updates it never
    /// waits: dropped when the queue is three quarters full.
    pub(crate) fn routing(&self, row: RoutingWrite) {
        if self.depth() >= self.capacity - self.capacity / 4 {
            log::debug!("[USG-004] 写入队列繁忙，跳过一次路由说明");
            return;
        }
        if let Err(Enqueue::Closed) = self.try_enqueue(Op::Routing(Box::new(row))) {
            log::warn!("[USG-004] 数据库写入线程已退出，丢弃一次写入");
        }
    }

    /// Queues a shadow sample (CCS-1310); never waits, dropped when the
    /// queue is three quarters full.
    pub(crate) fn shadow_sample(&self, row: crate::database::shadow_samples::ShadowRow) {
        self.shadow_op(ShadowOp::Insert(row));
    }

    /// Queues forgetting `app`'s samples of `candidate`.
    pub(crate) fn forget_shadow(&self, app: &str, candidate: &str) {
        self.shadow_op(ShadowOp::Forget {
            app: app.to_string(),
            candidate: candidate.to_string(),
        });
    }

    fn shadow_op(&self, op: ShadowOp) {
        if self.depth() >= self.capacity - self.capacity / 4 {
            log::debug!("[USG-004] 写入队列繁忙，跳过一次影子样本");
            return;
        }
        if let Err(Enqueue::Closed) = self.try_enqueue(Op::Shadow(Box::new(op))) {
            log::warn!("[USG-004] 数据库写入线程已退出，丢弃一次写入");
        }
    }

    /// Resolves once everything queued before it is written.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) async fn flush(&self) {
        let (ack, done) = oneshot::channel();
        if self.enqueue(Op::Flush(ack)).await {
            let _ = done.await;
        }
    }
}

/// Applies shadow-sample writes; every [`SHADOW_PRUNE_EVERY`] inserts the
/// retention runs too (CCS-1310).
fn write_shadow_ops(conn: &rusqlite::Connection, ops: &[ShadowOp]) {
    use crate::database::shadow_samples as samples;
    let mut inserted = 0u64;
    for op in ops {
        let result = match op {
            ShadowOp::Insert(row) => {
                inserted += 1;
                samples::insert_shadow_row(conn, row).map(|_| ())
            }
            ShadowOp::Forget { app, candidate } => {
                samples::delete_shadow_rows(conn, app, Some(candidate)).map(|_| ())
            }
        };
        if let Err(e) = result {
            log::warn!("[USG-004] 写入影子样本失败: {e}");
        }
    }
    if inserted == 0 {
        return;
    }
    let before = SHADOW_INSERTS.fetch_add(inserted, Ordering::Relaxed);
    if before / SHADOW_PRUNE_EVERY != (before + inserted) / SHADOW_PRUNE_EVERY {
        if let Err(e) = samples::prune_shadow_rows(
            conn,
            chrono::Utc::now().timestamp_millis(),
            samples::MAX_SAMPLE_AGE_DAYS * 86_400_000,
            samples::MAX_SAMPLES_PER_CANDIDATE,
        ) {
            log::warn!("[USG-004] 清理影子样本失败: {e}");
        }
    }
}

fn run(
    db: Arc<Database>,
    rx: mpsc::Receiver<Op>,
    rows_written: Arc<AtomicU64>,
    depth: Arc<AtomicUsize>,
) {
    crate::database::mark_thread_uncounted();
    // Each received operation frees its slot at once, so senders refill
    // the queue while this batch is assembled and written.
    let dequeued = || {
        depth.fetch_sub(1, Ordering::AcqRel);
        QUEUE_DEPTH.fetch_sub(1, Ordering::Relaxed);
    };
    while let Ok(first) = rx.recv() {
        dequeued();
        let mut batch = vec![first];
        while batch.len() < MAX_BATCH {
            match rx.try_recv() {
                Ok(op) => {
                    dequeued();
                    batch.push(op);
                }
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
    on_written: Option<OnWritten>,
    persist: bool,
    data_source: &'static str,
}

/// Writes one batch; returns the number of request-log rows stored.
fn write_batch(db: &Database, batch: Vec<Op>) -> u64 {
    let logger = UsageLogger::new(db);
    let mut rows: Vec<Pending> = Vec::new();
    let mut health: Vec<HealthWrite> = Vec::new();
    let mut routing: Vec<RoutingWrite> = Vec::new();
    let mut shadow: Vec<ShadowOp> = Vec::new();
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
                let data_source = row.data_source;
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
                    Ok(mut log) => {
                        // CCS-1212: the key id is a field of the row.
                        log.inbound_key_id = inbound_key_id;
                        rows.push(Pending {
                            log,
                            trace_id,
                            on_written,
                            persist,
                            data_source,
                        })
                    }
                    Err(e) => log::warn!("[USG-001] 记录使用量失败: {e}"),
                }
                acks.extend(ack);
            }
            Op::Log { row, trace_id, ack } => {
                rows.push(Pending {
                    log: *row,
                    trace_id,
                    on_written: None,
                    persist: true,
                    data_source: DATA_SOURCE_PROXY,
                });
                acks.extend(ack);
            }
            Op::Health { row, ack } => {
                health.push(row);
                acks.extend(ack);
            }
            Op::Routing(row) => routing.push(*row),
            Op::Shadow(op) => shadow.push(*op),
            Op::Flush(ack) => acks.push(ack),
        }
    }

    // Phase 2: one transaction for the whole batch.
    let mut stored = vec![false; rows.len()];
    let mut batch_seq = None;
    if rows.iter().any(|p| p.persist)
        || !health.is_empty()
        || !routing.is_empty()
        || !shadow.is_empty()
    {
        match db.conn.lock() {
            Ok(mut conn) => match conn.transaction() {
                Ok(tx) => {
                    for (i, pending) in rows.iter().enumerate() {
                        if !pending.persist {
                            continue;
                        }
                        let result =
                            crate::proxy::trace::sync_scope(pending.trace_id.clone(), || {
                                insert_request_log_from(&tx, &pending.log, pending.data_source)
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
                    for r in &routing {
                        if let Err(e) = tx.execute(
                            "INSERT OR REPLACE INTO request_routing_explanations
                                (trace_id, app_type, provider_id, explanation, created_at)
                             VALUES (?1, ?2, ?3, ?4, ?5)",
                            rusqlite::params![
                                r.trace_id,
                                r.app_type,
                                r.provider_id,
                                r.explanation,
                                r.created_at
                            ],
                        ) {
                            log::warn!("[USG-004] 写入路由说明失败: {e}");
                        }
                    }
                    write_shadow_ops(&tx, &shadow);
                    match tx.commit() {
                        // CCS-1007: numbered while the connection is held.
                        Ok(()) => {
                            batch_seq = Some(COMMITTED_BATCHES.fetch_add(1, Ordering::AcqRel) + 1)
                        }
                        Err(e) => {
                            log::warn!("[USG-004] 批量写入提交失败: {e}");
                            stored.iter_mut().for_each(|s| *s = false);
                        }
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
            CALLBACK_BATCH.with(|b| b.set(if ok { batch_seq } else { None }));
            callback(&pending.log);
            CALLBACK_BATCH.with(|b| b.set(None));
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
            data_source: DATA_SOURCE_PROXY,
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
            let writer = writer.clone();
            acks.push(tokio::spawn(async move {
                writer
                    .usage(
                        row(&format!("req-{i}")),
                        Some(Box::new(move |_| {
                            written.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        })),
                    )
                    .await
                    .unwrap();
            }));
        }
        let health = writer.health(HealthWrite {
            provider_id: "p".into(),
            app_type: "claude".into(),
            success: false,
            error_msg: Some("boom".into()),
            failure_threshold: 1,
        });
        for ack in acks {
            ack.await.unwrap();
        }
        health.await.unwrap();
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

    /// Holds the database connection for `hold` while `writes` usage rows
    /// arrive at an even pace over the hold, sampling the queue depth every
    /// 10 ms; then checks the bound, the dropped health update, the gauge,
    /// and that every row is written once the connection is free. Returns
    /// the deepest queue seen.
    async fn backpressure_under_load(capacity: usize, hold: Duration, writes: usize) -> usize {
        let db = Arc::new(Database::memory().unwrap());
        let writer = DbWriter::spawn_with_capacity(db.clone(), capacity);
        let dropped_before = dropped_health_writes();

        // Something else holds the connection (a restore, a migration).
        let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
        let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
        let holder = {
            let db = db.clone();
            std::thread::spawn(move || {
                let _conn = db.conn.lock().unwrap();
                held_tx.send(()).unwrap();
                let _ = hold_rx.recv();
            })
        };
        held_rx.recv().unwrap();

        // The load: writers keep arriving during the whole hold.
        let producer = {
            let writer = writer.clone();
            tokio::spawn(async move {
                let pace = hold / (writes as u32 * 2).max(1);
                let mut tasks = Vec::with_capacity(writes);
                for i in 0..writes {
                    let writer = writer.clone();
                    tasks.push(tokio::spawn(async move {
                        writer.usage(row(&format!("bp-{i}")), None).await.unwrap();
                    }));
                    if !pace.is_zero() {
                        tokio::time::sleep(pace).await;
                    }
                }
                tasks
            })
        };
        let started = std::time::Instant::now();
        let mut max_depth = 0;
        while started.elapsed() < hold {
            max_depth = max_depth.max(writer.depth());
            assert!(queue_depth() >= writer.depth().min(1));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // The depth is the reservation count: never above the capacity,
        // however many writers race for a slot.
        assert!(max_depth <= capacity, "depth {max_depth} > {capacity}");
        assert!(max_depth >= capacity - 1, "the queue filled up");
        // A health update is dropped (and acknowledged) instead of queued.
        writer
            .health(HealthWrite {
                provider_id: "p".into(),
                app_type: "claude".into(),
                success: true,
                error_msg: None,
                failure_threshold: 1,
            })
            .await
            .unwrap();
        assert!(dropped_health_writes() > dropped_before);
        let rendered = crate::proxy::metrics::prometheus::render_writer_gauges();
        assert!(rendered.contains("ccswitch_writer_queue_depth "));

        hold_tx.send(()).unwrap();
        holder.join().unwrap();
        for task in producer.await.unwrap() {
            task.await.unwrap();
        }
        writer.flush().await;
        let count: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, writes as i64);
        assert_eq!(writer.depth(), 0);
        max_depth
    }

    /// CCS-1013 AC: with the connection held under load, the queue stays
    /// within its capacity (writers wait instead of buffering), health
    /// updates are dropped first, the depth is visible, and everything
    /// queued is written once the connection is free. A short hold with a
    /// small queue keeps the default suite fast; the bound does not depend
    /// on the duration (see the ignored 10 s variant below).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn full_queue_applies_backpressure_and_drops_health_first() {
        backpressure_under_load(8, Duration::from_millis(400), 200).await;
    }

    /// CCS-1013 AC as written: the connection held for 10 s while 10,000
    /// usage rows arrive, with the production queue capacity. Too slow for
    /// the default suite; run with
    /// `cargo test --lib ten_second_hold -- --ignored`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "holds the connection for 10 s"]
    async fn ten_second_hold_under_load_stays_bounded() {
        let max_depth =
            backpressure_under_load(QUEUE_CAPACITY, Duration::from_secs(10), 10_000).await;
        eprintln!("deepest queue over the 10 s hold: {max_depth} / {QUEUE_CAPACITY}");
    }

    /// CCS-1010: shadow rows carry their data source.
    #[tokio::test]
    async fn rows_keep_their_data_source() {
        let db = Arc::new(Database::memory().unwrap());
        let writer = DbWriter::spawn(db.clone());
        let mut shadow = row("shadow:1");
        shadow.data_source = DATA_SOURCE_SHADOW;
        writer.usage(shadow, None).await.unwrap();
        writer.usage(row("live:1"), None).await.unwrap();
        let sources: Vec<String> = {
            let conn = db.conn.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT data_source FROM proxy_request_logs ORDER BY request_id")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.map(Result::unwrap).collect()
        };
        assert_eq!(sources, ["proxy", "shadow"]);
    }
}

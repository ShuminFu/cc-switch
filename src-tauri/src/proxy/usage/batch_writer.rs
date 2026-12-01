//! 代理用量日志的批量写入（REF-04）。
//!
//! 每个代理请求原先在 tokio worker 上同步执行一次 `INSERT`，与 UI 查询争用同一把
//! 连接锁。这里改为把日志行投递到一个专用线程：每 250 ms 或攒满 50 行，在一个事务里
//! 写入。每行的 `created_at` 在投递时取得，因此批量写入不改变时间戳；写入后的去重
//! 刷新与前端通知语义不变（通知每批一次，前端本来就做 200 ms 防抖）。

use super::logger::{
    after_request_needs_refresh, insert_request_log, refresh_after_logged, RequestLog,
};
use crate::database::Database;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 攒批的最长等待时间
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(250);
/// 单批最大行数
pub const MAX_BATCH: usize = 50;

enum Msg {
    Row(Box<RequestLog>, i64),
    Flush(Sender<()>),
}

/// 投递端；可廉价克隆，全部投递端释放后写入线程写完剩余行并退出。
#[derive(Clone)]
pub struct UsageWriteQueue {
    tx: Sender<Msg>,
    db: Arc<Database>,
}

impl UsageWriteQueue {
    pub fn spawn(db: Arc<Database>) -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let writer_db = db.clone();
        let spawned = std::thread::Builder::new()
            .name("usage-log-writer".into())
            .spawn(move || {
                let mut buf: Vec<(Box<RequestLog>, i64)> = Vec::new();
                let mut deadline: Option<Instant> = None;
                loop {
                    let msg = match deadline {
                        Some(d) => rx.recv_timeout(d.saturating_duration_since(Instant::now())),
                        None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    match msg {
                        Ok(Msg::Row(log, created_at)) => {
                            buf.push((log, created_at));
                            deadline.get_or_insert_with(|| Instant::now() + FLUSH_INTERVAL);
                            if buf.len() >= MAX_BATCH {
                                write_batch(&writer_db, &mut buf);
                                deadline = None;
                            }
                        }
                        Ok(Msg::Flush(ack)) => {
                            write_batch(&writer_db, &mut buf);
                            deadline = None;
                            let _ = ack.send(());
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            write_batch(&writer_db, &mut buf);
                            deadline = None;
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            write_batch(&writer_db, &mut buf);
                            break;
                        }
                    }
                }
            });
        if let Err(e) = spawned {
            log::error!("[USG-003] 无法启动用量写入线程，将退回同步写入: {e}");
        }
        Self { tx, db }
    }

    /// 投递一行；写入线程不可用时退回同步写入，日志不会丢。
    pub fn enqueue(&self, log: RequestLog) {
        let created_at = chrono::Utc::now().timestamp();
        if let Err(mpsc::SendError(Msg::Row(log, created_at))) =
            self.tx.send(Msg::Row(Box::new(log), created_at))
        {
            let mut one = vec![(log, created_at)];
            write_batch(&self.db, &mut one);
        }
    }

    /// 阻塞直到已投递的行全部落库（代理停止时与测试中使用）。
    pub fn flush(&self) {
        let (ack_tx, ack_rx) = mpsc::channel();
        if self.tx.send(Msg::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(Duration::from_secs(5));
        }
    }
}

fn write_batch(db: &Database, buf: &mut Vec<(Box<RequestLog>, i64)>) {
    if buf.is_empty() {
        // 没有用量行时也顺带写入排队中的供应商健康状态（REF-04）
        db.flush_provider_health();
        return;
    }
    let rows = std::mem::take(buf);
    let conn = match db.conn.lock() {
        Ok(c) => c,
        Err(poisoned) => poisoned.into_inner(),
    };
    let tx = match conn.unchecked_transaction() {
        Ok(tx) => tx,
        Err(e) => {
            log::warn!("[USG-001] 开启用量写入事务失败: {e}");
            return;
        }
    };
    // 同一事务里写入代理请求排队的供应商健康状态（REF-04）
    db.apply_pending_health(&tx);
    // The dedup refresh looks at a window around each row's time, and a batch
    // (250 ms) mostly shares one second: refresh once per distinct time, after
    // all inserts. Marking is monotonic, so the result is the same as per row.
    let mut refreshed = std::collections::BTreeSet::new();
    for (log, created_at) in &rows {
        match insert_request_log(&tx, log, *created_at) {
            Ok(()) => {
                if after_request_needs_refresh(log) {
                    refreshed.insert(*created_at);
                }
            }
            Err(e) => log::warn!("[USG-001] 记录使用量失败: {e}"),
        }
    }
    for created_at in refreshed {
        refresh_after_logged(&tx, created_at);
    }
    if let Err(e) = tx.commit() {
        log::warn!("[USG-001] 提交用量写入事务失败: {e}");
        return;
    }
    crate::usage_events::notify_log_recorded();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::usage::parser::TokenUsage;

    fn row(id: &str) -> RequestLog {
        RequestLog {
            request_id: id.to_string(),
            provider_id: "p".into(),
            app_type: "claude".into(),
            model: "m".into(),
            request_model: "m".into(),
            pricing_model: "m".into(),
            usage: TokenUsage::default(),
            cost: None,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".into(),
        }
    }

    fn count(db: &Database) -> i64 {
        let conn = db.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn rows_are_written_on_flush_and_after_the_interval() {
        let db = Arc::new(Database::memory().unwrap());
        let q = UsageWriteQueue::spawn(db.clone());
        q.enqueue(row("a"));
        q.enqueue(row("b"));
        q.flush();
        assert_eq!(count(&db), 2);

        q.enqueue(row("c"));
        std::thread::sleep(FLUSH_INTERVAL + Duration::from_millis(200));
        assert_eq!(count(&db), 3, "timer flush");
    }

    #[test]
    fn a_full_batch_is_written_without_waiting() {
        let db = Arc::new(Database::memory().unwrap());
        let q = UsageWriteQueue::spawn(db.clone());
        for i in 0..MAX_BATCH {
            q.enqueue(row(&format!("r{i}")));
        }
        let start = Instant::now();
        while count(&db) < MAX_BATCH as i64 && start.elapsed() < FLUSH_INTERVAL {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(count(&db), MAX_BATCH as i64);
    }

    #[test]
    fn remaining_rows_are_written_when_the_queue_is_dropped() {
        let db = Arc::new(Database::memory().unwrap());
        let q = UsageWriteQueue::spawn(db.clone());
        q.enqueue(row("x"));
        drop(q);
        let start = Instant::now();
        while count(&db) < 1 && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(count(&db), 1);
    }
}

//! Claude Code 会话日志使用追踪
//!
//! 从 ~/.claude/projects/ 下的 JSONL 会话文件中提取 token 使用数据，
//! 实现无代理模式下的使用统计。
//!
//! ## 数据流
//! ```text
//! ~/.claude/projects/*/*.jsonl → 增量解析 → 去重 → 费用计算 → proxy_request_logs 表
//! ```

use crate::config::get_claude_config_dir;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::session_usage_store::{
    self, notify_if_imported, parse_session_timestamp, upsert_sync_state,
    write_session_rows_batched, SessionUsageRow, SyncStateUpdate,
};
use crate::services::usage_stats::effective_usage_log_filter;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 同步结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSyncResult {
    pub imported: u32,
    pub skipped: u32,
    pub files_scanned: u32,
    pub errors: Vec<String>,
}

/// 数据来源分布
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSourceSummary {
    pub data_source: String,
    pub request_count: u32,
    pub total_cost_usd: String,
}

/// 从 JSONL 中解析出的 assistant 消息使用数据
#[derive(Debug)]
struct ParsedAssistantUsage {
    message_id: String,
    model: String,
    input_tokens: u32,
    output_tokens: u32,
    cache_read_tokens: u32,
    cache_creation_tokens: u32,
    stop_reason: Option<String>,
    timestamp: Option<String>,
    session_id: Option<String>,
}

/// 同步 Claude Code 会话日志到使用统计数据库
pub fn sync_claude_session_logs(db: &Database) -> Result<SessionSyncResult, AppError> {
    sync_claude_projects_dir(db, &get_claude_config_dir().join("projects"))
}

/// 同步指定 projects 目录下的全部 Claude Code 会话日志。
fn sync_claude_projects_dir(
    db: &Database,
    projects_dir: &Path,
) -> Result<SessionSyncResult, AppError> {
    if !projects_dir.exists() {
        return Ok(SessionSyncResult {
            imported: 0,
            skipped: 0,
            files_scanned: 0,
            errors: vec![],
        });
    }

    let mut result = SessionSyncResult {
        imported: 0,
        skipped: 0,
        files_scanned: 0,
        errors: vec![],
    };

    // 收集所有 .jsonl 文件
    let jsonl_files = collect_jsonl_files(projects_dir);

    for file_path in &jsonl_files {
        result.files_scanned += 1;

        match sync_single_file(db, file_path) {
            Ok((imported, skipped)) => {
                result.imported += imported;
                result.skipped += skipped;
            }
            Err(e) => {
                let msg = format!("{}: {e}", file_path.display());
                log::warn!("[SESSION-SYNC] 文件解析失败: {msg}");
                result.errors.push(msg);
            }
        }
    }

    if result.imported > 0 {
        log::info!(
            "[SESSION-SYNC] 同步完成: 导入 {} 条, 跳过 {} 条, 扫描 {} 个文件",
            result.imported,
            result.skipped,
            result.files_scanned
        );
    }

    Ok(result)
}

/// 收集目录下所有 .jsonl 文件（含子 agent 文件）
///
/// 扫描固定深度，不使用递归，避免死循环：
///   projects_dir/项目目录/*.jsonl                                      (主会话)
///   projects_dir/项目目录/SESSION_ID/subagents/*.jsonl                  (Task/Agent 子 agent)
///   projects_dir/项目目录/SESSION_ID/subagents/workflows/wf_*/*.jsonl   (Workflow 子 agent)
///
/// 最后一层是 Claude Code Workflow 功能产生的子 agent transcript，比普通子
/// agent 多嵌套一层 `workflows/wf_<ID>/`。漏掉这一层会让 Workflow 的 token
/// 用量完全不计入统计；`journal.jsonl` 不含 `type=="assistant"` 行，解析时
/// 会被 `sync_single_file` 天然跳过，因此这里无需按文件名过滤。
fn collect_jsonl_files(projects_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();

    let entries = match fs::read_dir(projects_dir) {
        Ok(e) => e,
        Err(_) => return files,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        // 每个项目目录下的 .jsonl 文件
        if let Ok(sub_entries) = fs::read_dir(&path) {
            for sub_entry in sub_entries.flatten() {
                let sub_path = sub_entry.path();
                if sub_path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                    // 主会话 JSONL 文件
                    files.push(sub_path);
                } else if sub_path.is_dir() {
                    // 扫描子 agent 目录: 项目/SESSION_ID/subagents/*.jsonl
                    let subagents_dir = sub_path.join("subagents");
                    if subagents_dir.is_dir() {
                        push_jsonl_children(&subagents_dir, &mut files);

                        // 额外下探 Workflow 子 agent:
                        // 项目/SESSION_ID/subagents/workflows/wf_<ID>/*.jsonl
                        let workflows_dir = subagents_dir.join("workflows");
                        if workflows_dir.is_dir() {
                            if let Ok(wf_entries) = fs::read_dir(&workflows_dir) {
                                for wf_entry in wf_entries.flatten() {
                                    let wf_path = wf_entry.path();
                                    if wf_path.is_dir() {
                                        push_jsonl_children(&wf_path, &mut files);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    files
}

/// 将 `dir` 下直接子层的所有 `.jsonl` 文件追加到 `files`（不递归）。
fn push_jsonl_children(dir: &Path, files: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                files.push(path);
            }
        }
    }
}

/// 只产出「完整」行的 JSONL 读取器，供增量解析器计算可持久化的行 offset。
///
/// `BufRead::lines()` 会把末尾缺 `\n` 的半截行当作 `Ok` 返回、把截断在
/// UTF-8 中间的行当作 `Err` 返回，调用方若照常计数并持久化 offset，与 CLI
/// 写入竞争的那一行就会被永久跳过。本读取器：
/// - 按 `\n` 切行，去掉 `\n` 与一个结尾 `\r`，行号与 `lines()` 完全一致
///   （空行同样计数）；
/// - 用 `String::from_utf8_lossy` 解码，非法 UTF-8 的中间行不再被整行丢弃；
/// - 末尾无 `\n` 的残块只有在本身是完整 JSON 值时才产出并计数（截断的 JSON
///   对象无法解析，因而安全；否则一条永远不补换行的末行会饿死）；不完整时停止，
///   留待下次同步在写入完成后重读。
///
/// 读到 I/O 错误时同样停止且不计数该行。
pub(crate) struct CompleteJsonlLines<R> {
    reader: R,
    buf: Vec<u8>,
    consumed: i64,
    finished: bool,
}

impl<R: BufRead> CompleteJsonlLines<R> {
    pub(crate) fn new(reader: R) -> Self {
        Self {
            reader,
            buf: Vec::new(),
            consumed: 0,
            finished: false,
        }
    }

    /// 已完整消费（并已产出）的行数，即可安全持久化的 `last_line_offset`。
    pub(crate) fn lines_consumed(&self) -> i64 {
        self.consumed
    }
}

impl<R: BufRead> Iterator for CompleteJsonlLines<R> {
    /// (从 1 开始的行号, 行内容)
    type Item = (i64, String);

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        self.buf.clear();
        loop {
            match self.reader.read_until(b'\n', &mut self.buf) {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.finished = true;
                    return None;
                }
            }
        }
        if self.buf.is_empty() {
            self.finished = true;
            return None;
        }

        if self.buf.last() == Some(&b'\n') {
            self.buf.pop();
            if self.buf.last() == Some(&b'\r') {
                self.buf.pop();
            }
        } else {
            // 文件末尾的未终结残块：只有完整 JSON 值才算一行
            self.finished = true;
            if serde_json::from_slice::<serde::de::IgnoredAny>(self.buf.trim_ascii()).is_err() {
                return None;
            }
        }

        self.consumed += 1;
        Some((
            self.consumed,
            String::from_utf8_lossy(&self.buf).into_owned(),
        ))
    }
}

/// 同步单个 JSONL 文件，返回 (imported, skipped)
fn sync_single_file(db: &Database, file_path: &Path) -> Result<(u32, u32), AppError> {
    let file_path_str = file_path.to_string_lossy().to_string();

    // 获取文件元数据
    let metadata = fs::metadata(file_path)
        .map_err(|e| AppError::Config(format!("无法读取文件元数据: {e}")))?;
    let file_modified = metadata_modified_nanos(&metadata);

    // 检查同步状态
    let (last_modified, last_offset) = get_sync_state(db, &file_path_str)?;

    // 文件未变化则跳过
    if file_modified <= last_modified {
        return Ok((0, 0));
    }

    // 从上次偏移位置开始增量解析
    let file =
        fs::File::open(file_path).map_err(|e| AppError::Config(format!("无法打开文件: {e}")))?;
    let reader = BufReader::new(file);

    let mut lines = CompleteJsonlLines::new(reader);
    let mut messages: HashMap<String, ParsedAssistantUsage> = HashMap::new();
    let mut current_session_id: Option<String> = None;

    for (line_offset, line) in lines.by_ref() {
        // 跳过已处理的行
        if line_offset <= last_offset {
            continue;
        }

        if line.trim().is_empty() {
            continue;
        }

        let value: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        // 提取 session ID (从 system 或首条消息)
        if current_session_id.is_none() {
            if let Some(sid) = value.get("sessionId").and_then(|v| v.as_str()) {
                current_session_id = Some(sid.to_string());
            }
        }

        // 只处理 assistant 类型的消息
        if value.get("type").and_then(|t| t.as_str()) != Some("assistant") {
            continue;
        }

        let message = match value.get("message") {
            Some(m) => m,
            None => continue,
        };

        let msg_id = match message.get("id").and_then(|v| v.as_str()) {
            Some(id) => id.to_string(),
            None => continue,
        };

        let usage = match message.get("usage") {
            Some(u) => u,
            None => continue,
        };

        let parsed = ParsedAssistantUsage {
            message_id: msg_id.clone(),
            model: message
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string(),
            input_tokens: usage
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            output_tokens: usage
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            cache_read_tokens: usage
                .get("cache_read_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            cache_creation_tokens: usage
                .get("cache_creation_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            stop_reason: message
                .get("stop_reason")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            timestamp: value
                .get("timestamp")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            session_id: current_session_id.clone(),
        };

        // 按 message.id 去重：优先保留有 stop_reason 的条目，否则保留最新的
        let should_replace = match messages.get(&msg_id) {
            None => true,
            Some(existing) => {
                // 新条目有 stop_reason 而旧条目没有 → 替换
                if parsed.stop_reason.is_some() && existing.stop_reason.is_none() {
                    true
                }
                // 两个都有或都没有 stop_reason → 取 output_tokens 更大的
                else if parsed.stop_reason.is_some() == existing.stop_reason.is_some() {
                    parsed.output_tokens > existing.output_tokens
                } else {
                    false
                }
            }
        };

        if should_replace {
            messages.insert(msg_id, parsed);
        }
    }

    // 先收集本文件的全部行，再分批写入数据库
    let mut pending: Vec<(String, &ParsedAssistantUsage)> = Vec::with_capacity(messages.len());
    for msg in messages.values() {
        // 只要产生了真实计费 token 就导入，不再强制要求 stop_reason 或 output>0。
        //
        // Anthropic 在受理请求时即对 input + cache_read + cache_creation 计费
        // （这些在请求开始就确定），output 按实际生成量计。Workflow / 子 agent 的
        // 并行短命请求经常只写了 message_start 快照（output=1、stop_reason=None）
        // 却没有写最终块，但其 cache/input 成本已被真实计费。旧逻辑用 stop_reason
        // 非空 + output>0 双重过滤，会把这类请求整条丢弃，实测系统性低估约 4.1%，
        // 且 92% 集中在 workflow/subagent。这里改为「任一计费维度 > 0 即导入」。
        //
        // 去重选择逻辑（上方按 message.id 取 stop_reason 优先 / output 最大者）保持
        // 不变：它选出的代表行的 input/cache 本就准确；request_id = session:msg_id
        // 主键保证一个 message 仍只落库一次，放宽 gate 不会双算。若本轮恰好在
        // 快照与最终块之间同步、先导入了快照，下一轮解析到的最终块会经
        // `decide_session_write` 原地升级该行（output 只增不减）。
        let has_billable_tokens = msg.input_tokens > 0
            || msg.output_tokens > 0
            || msg.cache_read_tokens > 0
            || msg.cache_creation_tokens > 0;
        if !has_billable_tokens {
            continue;
        }

        let request_id = format!(
            "{}{}",
            crate::proxy::usage::parser::SESSION_REQUEST_ID_PREFIX,
            msg.message_id
        );
        pending.push((request_id, msg));
    }
    let rows: Vec<SessionUsageRow> = pending
        .iter()
        .map(|(request_id, msg)| claude_session_row(request_id, msg))
        .collect();

    // 同步进度与最后一批行同事务提交：只记录完整消费的行，末尾半截行留待下次重读。
    // 瞬时数据库错误时返回 Err，进度不变，下次整份重读（已提交的行按 request_id 去重）。
    let stats = write_session_rows_batched(
        db,
        &session_usage_store::CLAUDE,
        &rows,
        Some(SyncStateUpdate {
            file_path: &file_path_str,
            last_modified: file_modified,
            last_offset: lines.lines_consumed(),
        }),
    )?;
    notify_if_imported(stats.imported());

    Ok((stats.imported(), stats.skipped))
}

/// 判断一条会话消息是否属于「已被 rollup 剪枝的历史」的重读，应跳过不导入。
///
/// `rollup_and_prune` 会把早于 [`crate::database::session_reimport_cutoff`] 的明细行
/// 汇总进 `usage_daily_rollups` 后删除，此后按 `request_id` 去重就失效了。若一个
/// 已同步过的文件/会话（`has_prior_sync_state`）被续写（如 `gemini --resume`、
/// `opencode -s`）而整体重读，其中的旧消息会以原始 `created_at` 重新插入，与该日
/// rollup 重复计数，下次剪枝还会再次累加进 rollup，造成历史用量永久膨胀。
///
/// 代价（有意为之）：在已同步文件/会话里**首次**出现、且时间戳早于 cutoff 的消息
/// 也会被跳过而少计。首次导入（无同步状态）不受影响，仍导入完整历史。
pub(crate) fn is_pruned_reimport(created_at: i64, has_prior_sync_state: bool, cutoff: i64) -> bool {
    has_prior_sync_state && created_at < cutoff
}

/// 获取 session_log_sync 表中某条目的同步进度。
///
/// Shared by all session_usage_* parsers.
pub(crate) fn get_sync_state(db: &Database, file_path: &str) -> Result<(i64, i64), AppError> {
    let conn = lock_conn!(db.conn);
    let result = conn.query_row(
        "SELECT last_modified, last_line_offset FROM session_log_sync WHERE file_path = ?1",
        rusqlite::params![file_path],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    );
    Ok(result.unwrap_or((0, 0)))
}

/// 返回文件 mtime 的纳秒时间戳。
///
/// `session_log_sync.last_modified` 旧数据是秒级时间戳；新写入纳秒值不需要
/// schema 迁移，旧值会自然触发一次增量重扫，并继续依赖行 offset 避免重复导入。
pub(crate) fn metadata_modified_nanos(metadata: &fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

/// 更新 session_log_sync 表中某条目的同步进度。
///
/// Shared by all session_usage_* parsers.
pub(crate) fn update_sync_state(
    db: &Database,
    file_path: &str,
    last_modified: i64,
    last_offset: i64,
) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    upsert_sync_state(
        &conn,
        &SyncStateUpdate {
            file_path,
            last_modified,
            last_offset,
        },
    )
    .map_err(|e| AppError::Database(format!("更新同步状态失败: {e}")))
}

/// 一条 Claude assistant 消息对应的会话用量行。
///
/// 写入时：新插入，或把已有快照行升级为更完整的用量，均计入 imported；已存在
/// 相同/更完整的行、他源行、命中 proxy 去重或 INSERT 未写入任何行则计为跳过。
fn claude_session_row<'a>(
    request_id: &'a str,
    msg: &'a ParsedAssistantUsage,
) -> SessionUsageRow<'a> {
    SessionUsageRow {
        request_id,
        model: &msg.model,
        input: msg.input_tokens,
        output: msg.output_tokens,
        cache_read: msg.cache_read_tokens,
        cache_creation: msg.cache_creation_tokens,
        session_id: msg.session_id.as_deref(),
        created_at: parse_session_timestamp(msg.timestamp.as_deref()),
        cost_override: None,
    }
}

/// 查询数据来源分布统计
pub fn get_data_source_breakdown(db: &Database) -> Result<Vec<DataSourceSummary>, AppError> {
    let conn = lock_conn!(db.conn);

    let effective_filter = effective_usage_log_filter("l");
    let sql = format!(
        "SELECT COALESCE(l.data_source, 'proxy') as ds, COUNT(*) as cnt,
                COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) as cost
         FROM proxy_request_logs l
         WHERE {effective_filter}
         GROUP BY ds
         ORDER BY cnt DESC"
    );

    let mut stmt = conn.prepare(&sql)?;

    let rows = stmt.query_map([], |row| {
        Ok(DataSourceSummary {
            data_source: row.get(0)?,
            request_count: row.get::<_, i64>(1)? as u32,
            total_cost_usd: format!("{:.6}", row.get::<_, f64>(2)?),
        })
    })?;

    let mut summaries = Vec::new();
    for row in rows {
        summaries.push(row.map_err(|e| AppError::Database(e.to_string()))?);
    }

    Ok(summaries)
}

/// 会话解析器测试共用的小工具。
#[cfg(test)]
pub(crate) mod test_support {
    use crate::database::{lock_conn, Database};
    use crate::error::AppError;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    /// 把文件 mtime 设为固定的 epoch 秒，使「文件已变化」判定在测试中确定可控。
    pub(crate) fn set_mtime_secs(path: &Path, secs: u64) {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open file to set mtime");
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
            .expect("set mtime");
    }

    /// 以追加方式写入文本（不自动补换行）。
    pub(crate) fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .expect("open file for append");
        file.write_all(text.as_bytes()).expect("append");
    }

    /// 把 `SELECT * FROM proxy_request_logs ORDER BY request_id` 逐列转成稳定文本，
    /// 用于逐列比对写入结果（每行一条记录，`列=值` 以 `; ` 分隔）。
    pub(crate) fn dump_request_log_rows(db: &Database) -> Result<String, AppError> {
        use rusqlite::types::ValueRef;

        let conn = lock_conn!(db.conn);
        let mut stmt = conn.prepare("SELECT * FROM proxy_request_logs ORDER BY request_id")?;
        let columns: Vec<String> = stmt.column_names().iter().map(|c| c.to_string()).collect();
        let mut rows = stmt.query([])?;
        let mut out = String::new();
        while let Some(row) = rows.next()? {
            let mut fields = Vec::with_capacity(columns.len());
            for (index, column) in columns.iter().enumerate() {
                let value = match row.get_ref(index)? {
                    ValueRef::Null => "NULL".to_string(),
                    ValueRef::Integer(v) => v.to_string(),
                    ValueRef::Real(v) => format!("{v:?}"),
                    ValueRef::Text(v) => format!("'{}'", String::from_utf8_lossy(v)),
                    ValueRef::Blob(v) => format!("blob({})", v.len()),
                };
                fields.push(format!("{column}={value}"));
            }
            out.push_str(&fields.join("; "));
            out.push('\n');
        }
        Ok(out)
    }

    /// 让之后对 proxy_request_logs 的每条 INSERT 都静默写入 0 行
    /// （`RAISE(IGNORE)`），用于观察「INSERT 未写入任何行」时各解析器的计数口径。
    pub(crate) fn make_request_log_inserts_noop(db: &Database) -> Result<(), AppError> {
        let conn = lock_conn!(db.conn);
        conn.execute_batch(
            "CREATE TRIGGER test_noop_request_log_insert
             BEFORE INSERT ON proxy_request_logs
             BEGIN SELECT RAISE(IGNORE); END;",
        )?;
        Ok(())
    }

    /// 当前 proxy_request_logs 行数。
    pub(crate) fn request_log_count(db: &Database) -> Result<i64, AppError> {
        let conn = lock_conn!(db.conn);
        Ok(
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?,
        )
    }

    /// proxy_request_logs 中不同 request_id 的个数。
    pub(crate) fn distinct_request_id_count(db: &Database) -> Result<i64, AppError> {
        let conn = lock_conn!(db.conn);
        Ok(conn.query_row(
            "SELECT COUNT(DISTINCT request_id) FROM proxy_request_logs",
            [],
            |row| row.get(0),
        )?)
    }

    /// 之后在该连接上提交的写事务计数（`commit_hook`，只读语句不计）。
    pub(crate) fn count_commits(db: &Database) -> Result<Arc<AtomicUsize>, AppError> {
        let counter = Arc::new(AtomicUsize::new(0));
        let hook_counter = Arc::clone(&counter);
        let conn = lock_conn!(db.conn);
        conn.commit_hook(Some(move || {
            hook_counter.fetch_add(1, Ordering::SeqCst);
            false
        }));
        Ok(counter)
    }

    /// 让之后第 `nth` 次（从 1 起）提交失败：commit hook 返回 true 时 SQLite 把
    /// COMMIT 改为 ROLLBACK 并返回错误，模拟提交阶段的瞬时故障。
    pub(crate) fn fail_nth_commit(db: &Database, nth: usize) -> Result<(), AppError> {
        let mut seen = 0;
        let conn = lock_conn!(db.conn);
        conn.commit_hook(Some(move || {
            seen += 1;
            seen == nth
        }));
        Ok(())
    }

    pub(crate) fn clear_commit_hook(db: &Database) -> Result<(), AppError> {
        let conn = lock_conn!(db.conn);
        conn.commit_hook(None::<fn() -> bool>);
        Ok(())
    }

    /// 把 `max_page_count` 设为当前页数：之后任何需要新页的写入都以 `SQLITE_FULL` 失败。
    pub(crate) fn freeze_db_growth(db: &Database) -> Result<(), AppError> {
        let conn = lock_conn!(db.conn);
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0))?;
        let limit: i64 =
            conn.query_row(&format!("PRAGMA max_page_count = {pages}"), [], |row| {
                row.get(0)
            })?;
        assert_eq!(
            limit, pages,
            "max_page_count must be lowered to the current page count"
        );
        Ok(())
    }

    /// 撤销 [`freeze_db_growth`]。
    pub(crate) fn allow_db_growth(db: &Database) -> Result<(), AppError> {
        let conn = lock_conn!(db.conn);
        conn.query_row("PRAGMA max_page_count = 1073741823", [], |row| {
            row.get::<_, i64>(0)
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{append, set_mtime_secs};
    use super::*;
    use crate::proxy::usage::calculator::CostCalculator;
    use crate::proxy::usage::parser::TokenUsage;
    use crate::services::usage_stats::find_model_pricing;
    use rust_decimal::Decimal;
    use tempfile::tempdir;

    const SONNET: &str = "claude-sonnet-4-5";

    fn claude_line(
        msg_id: &str,
        output: u32,
        stop_reason: Option<&str>,
        timestamp: &str,
    ) -> String {
        serde_json::json!({
            "type": "assistant",
            "sessionId": "session-resync",
            "timestamp": timestamp,
            "message": {
                "id": msg_id,
                "model": SONNET,
                "stop_reason": stop_reason,
                "usage": {
                    "input_tokens": 3,
                    "output_tokens": output,
                    "cache_read_input_tokens": 5000,
                    "cache_creation_input_tokens": 10000
                }
            }
        })
        .to_string()
    }

    /// (output_tokens, total_cost_usd, created_at, data_source)
    fn claude_row(db: &Database, request_id: &str) -> Result<(i64, String, i64, String), AppError> {
        let conn = lock_conn!(db.conn);
        Ok(conn.query_row(
            "SELECT output_tokens, total_cost_usd, created_at, data_source
             FROM proxy_request_logs WHERE request_id = ?1",
            [request_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?)
    }

    fn expected_claude_total_cost(db: &Database, output: u32) -> Result<String, AppError> {
        let conn = lock_conn!(db.conn);
        let pricing = find_model_pricing(&conn, SONNET).expect("seeded sonnet pricing");
        let usage = TokenUsage {
            input_tokens: 3,
            output_tokens: output,
            cache_read_tokens: 5000,
            cache_creation_tokens: 10000,
            model: Some(SONNET.to_string()),
            message_id: None,
        };
        Ok(
            CostCalculator::calculate(&usage, &pricing, Decimal::from(1))
                .total_cost
                .to_string(),
        )
    }

    fn collect_complete_lines(bytes: &[u8]) -> (Vec<(i64, String)>, i64) {
        let mut lines = CompleteJsonlLines::new(std::io::Cursor::new(bytes));
        let collected: Vec<_> = lines.by_ref().collect();
        (collected, lines.lines_consumed())
    }

    #[test]
    fn complete_lines_numbering_matches_std_lines() {
        // 空行、CRLF、非法 UTF-8 的中间行、全部以 \n 结尾
        let mut fixture: Vec<u8> = Vec::new();
        fixture.extend_from_slice(b"{\"a\":1}\n");
        fixture.extend_from_slice(b"\n");
        fixture.extend_from_slice(b"{\"b\":2}\r\n");
        fixture.extend_from_slice(b"{\"bad\":\"\xff\xfe\"}\n");
        fixture.extend_from_slice(b"   \n");
        fixture.extend_from_slice(b"{\"c\":3}\n");

        let std_lines: Vec<std::io::Result<String>> =
            BufReader::new(std::io::Cursor::new(&fixture))
                .lines()
                .collect();
        let (ours, consumed) = collect_complete_lines(&fixture);

        assert_eq!(ours.len(), std_lines.len());
        assert_eq!(consumed, std_lines.len() as i64);
        for (index, ((line_no, line), std_line)) in ours.iter().zip(&std_lines).enumerate() {
            assert_eq!(*line_no, index as i64 + 1);
            match std_line {
                Ok(expected) => assert_eq!(line, expected),
                // std 对非法 UTF-8 行返回 Err；这里按 lossy 解码保留该行
                Err(_) => assert_eq!(line, "{\"bad\":\"\u{FFFD}\u{FFFD}\"}"),
            }
        }
        assert!(std_lines[3].is_err(), "fixture 必须包含非法 UTF-8 行");
        assert_eq!(ours[2].1, "{\"b\":2}", "CRLF 的 \\r 必须被去掉");
    }

    #[test]
    fn complete_lines_skips_unterminated_partial_json() {
        let (lines, consumed) = collect_complete_lines(b"{\"a\":1}\n{\"b\":");
        assert_eq!(lines, vec![(1, "{\"a\":1}".to_string())]);
        assert_eq!(consumed, 1);

        // 末尾仅有空白的残块同样不计数
        let (lines, consumed) = collect_complete_lines(b"{\"a\":1}\n  ");
        assert_eq!(lines.len(), 1);
        assert_eq!(consumed, 1);

        let (lines, consumed) = collect_complete_lines(b"");
        assert!(lines.is_empty());
        assert_eq!(consumed, 0);
    }

    #[test]
    fn complete_lines_accepts_unterminated_complete_json() {
        let (lines, consumed) = collect_complete_lines(b"{\"a\":1}\n{\"b\":2}");
        assert_eq!(
            lines,
            vec![(1, "{\"a\":1}".to_string()), (2, "{\"b\":2}".to_string())]
        );
        assert_eq!(consumed, 2);
    }

    #[test]
    fn test_partial_trailing_line_is_retried_next_sync() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session.jsonl");
        let file_key = file.to_string_lossy().to_string();

        let line1 = claude_line("msg_one", 10, Some("end_turn"), "2026-04-05T12:00:00Z");
        let line2 = claude_line("msg_two", 20, Some("end_turn"), "2026-04-05T12:01:00Z");
        let (head, tail) = line2.split_at(line2.len() / 2);

        // 同步与 CLI 写第 2 行竞争：只写了一半、没有换行
        fs::write(&file, format!("{line1}\n{head}")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        assert_eq!(
            get_sync_state(&db, &file_key)?.1,
            1,
            "半截行不得计入 offset"
        );

        // 写入完成后，下次同步必须导入第 2 行
        append(&file, &format!("{tail}\n"));
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 2);

        let conn = lock_conn!(db.conn);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 2);
        Ok(())
    }

    #[test]
    fn test_is_pruned_reimport_table() {
        let cutoff = 1_000;
        // (created_at, has_prior_sync_state, expected)
        let cases = [
            (999, true, true),
            (1_000, true, false),
            (1_001, true, false),
            (999, false, false),
            (1_001, false, false),
            (0, true, true),
        ];
        for (created_at, has_prior, expected) in cases {
            assert_eq!(
                is_pruned_reimport(created_at, has_prior, cutoff),
                expected,
                "created_at={created_at}, has_prior={has_prior}"
            );
        }
    }

    /// 逐列快照：Claude 解析器对固定 fixture 写入的行（含快照行升级）。
    const CLAUDE_GOLDEN_ROWS: &str = concat!(
        "request_id='session:msg_a'; provider_id='_session'; app_type='claude'; model='claude-sonnet-4-5'; request_model='claude-sonnet-4-5'; pricing_model=NULL; input_tokens=3; output_tokens=150; cache_read_tokens=5000; cache_creation_tokens=10000; input_token_semantics=0; input_cost_usd='0.000009'; output_cost_usd='0.00225'; cache_read_cost_usd='0.0015'; cache_creation_cost_usd='0.0375'; total_cost_usd='0.041259'; latency_ms=0; first_token_ms=NULL; duration_ms=NULL; status_code=200; error_message=NULL; session_id='session-resync'; provider_type='session_log'; is_streaming=1; cost_multiplier='1.0'; created_at=1775390400; data_source='session_log'\n",
        "request_id='session:msg_b'; provider_id='_session'; app_type='claude'; model='claude-sonnet-4-5'; request_model='claude-sonnet-4-5'; pricing_model=NULL; input_tokens=3; output_tokens=1349; cache_read_tokens=5000; cache_creation_tokens=10000; input_token_semantics=0; input_cost_usd='0.000009'; output_cost_usd='0.020235'; cache_read_cost_usd='0.0015'; cache_creation_cost_usd='0.0375'; total_cost_usd='0.059244'; latency_ms=0; first_token_ms=NULL; duration_ms=NULL; status_code=200; error_message=NULL; session_id='session-resync'; provider_type='session_log'; is_streaming=1; cost_multiplier='1.0'; created_at=1775390460; data_source='session_log'\n",
    );

    #[test]
    fn characterize_claude_session_writes() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::dump_request_log_rows;
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("characterize.jsonl");
        let final_a = claude_line("msg_a", 150, Some("end_turn"), "2026-04-05T12:00:00Z");
        let snapshot_b = claude_line("msg_b", 1, None, "2026-04-05T12:01:00Z");
        let zero = r#"{"type":"assistant","sessionId":"session-resync","timestamp":"2026-04-05T12:02:00Z","message":{"id":"msg_zero","model":"claude-sonnet-4-5","usage":{"input_tokens":0,"output_tokens":0}}}"#;
        fs::write(&file, format!("{final_a}\n{snapshot_b}\n{zero}\n")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        take_notify_count();

        assert_eq!(sync_single_file(&db, &file)?, (2, 0));
        // DATA-06：每个文件至多通知一次（此前逐行通知）
        assert_eq!(take_notify_count(), 1);

        // mtime 变了但没有新行：什么都不做
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_file(&db, &file)?, (0, 0));
        assert_eq!(take_notify_count(), 0);

        // 最终块升级快照行：计入 imported 并通知
        let final_b = claude_line("msg_b", 1349, Some("end_turn"), "2026-04-05T12:01:30Z");
        append(&file, &format!("{final_b}\n"));
        set_mtime_secs(&file, 1_900_000_200);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        assert_eq!(take_notify_count(), 1);

        // 未变化的重复最终块：跳过、不通知
        append(&file, &format!("{final_b}\n"));
        set_mtime_secs(&file, 1_900_000_300);
        assert_eq!(sync_single_file(&db, &file)?, (0, 1));
        assert_eq!(take_notify_count(), 0);

        let rows = dump_request_log_rows(&db)?;
        assert_eq!(rows, CLAUDE_GOLDEN_ROWS, "actual rows:\n{rows}");
        Ok(())
    }

    #[test]
    fn characterize_claude_insert_that_writes_nothing() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::{
            make_request_log_inserts_noop, request_log_count,
        };
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        make_request_log_inserts_noop(&db)?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("noop.jsonl");
        let line = claude_line("msg_a", 150, Some("end_turn"), "2026-04-05T12:00:00Z");
        fs::write(&file, format!("{line}\n")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        take_notify_count();

        // DATA-18：imported 只统计真正写入的行（此前此处被计为 imported 而虚增）
        assert_eq!(sync_single_file(&db, &file)?, (0, 1));
        assert_eq!(take_notify_count(), 0);
        assert_eq!(request_log_count(&db)?, 0);
        Ok(())
    }

    #[test]
    fn test_resync_updates_snapshot_to_final_usage() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session.jsonl");

        // 第一轮：同步恰好落在 message_start 快照之后、最终块之前
        let snapshot = claude_line("msg_resync", 1, None, "2026-04-05T12:00:00Z");
        fs::write(&file, format!("{snapshot}\n")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        let (output, snapshot_cost, created_at, _) = claude_row(&db, "session:msg_resync")?;
        assert_eq!(output, 1);
        assert_eq!(snapshot_cost, expected_claude_total_cost(&db, 1)?);

        // 第二轮：最终块（同一 message.id）追加在已同步 offset 之后
        let final_line = claude_line("msg_resync", 1349, Some("end_turn"), "2026-04-05T12:00:30Z");
        append(&file, &format!("{final_line}\n"));
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(
            sync_single_file(&db, &file)?,
            (1, 0),
            "升级快照行应计入 imported"
        );

        let (output, final_cost, final_created_at, data_source) =
            claude_row(&db, "session:msg_resync")?;
        assert_eq!(output, 1349, "快照行必须升级为最终 output");
        assert_eq!(final_cost, expected_claude_total_cost(&db, 1349)?);
        assert_ne!(final_cost, snapshot_cost, "费用必须按最终用量重算");
        assert_eq!(final_created_at, created_at, "created_at 必须保持不变");
        assert_eq!(data_source, "session_log");

        let conn = lock_conn!(db.conn);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 1);
        Ok(())
    }

    #[test]
    fn test_updated_session_row_is_deduped_against_proxy_row() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session.jsonl");
        let started_at = chrono::DateTime::parse_from_rfc3339("2026-04-05T12:00:00Z")
            .unwrap()
            .timestamp();

        // 同一次调用经代理记录的最终用量
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES ('proxy-req', 'p1', 'claude', ?1, ?1, 3, 1349, 5000, 10000,
                          '0.5', 100, 200, ?2, 'proxy')",
                rusqlite::params![SONNET, started_at + 2],
            )?;
        }

        let snapshot = claude_line("msg_dedup", 1, None, "2026-04-05T12:00:00Z");
        fs::write(&file, format!("{snapshot}\n")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        // 快照行 output 与 proxy 行不同，修复前它会与 proxy 行重复计入
        let before = db.get_usage_summary(None, None, None, None, None)?;
        assert_eq!(before.total_requests, 2);

        let final_line = claude_line("msg_dedup", 1349, Some("end_turn"), "2026-04-05T12:00:30Z");
        append(&file, &format!("{final_line}\n"));
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        let after = db.get_usage_summary(None, None, None, None, None)?;
        assert_eq!(after.total_requests, 1, "升级后应只计一次");
        assert_eq!(after.total_input_tokens, 3);
        assert_eq!(after.total_output_tokens, 1349);
        assert_eq!(after.total_cache_read_tokens, 5000);
        assert_eq!(after.total_cache_creation_tokens, 10000);
        let total_cost: f64 = after.total_cost.parse().unwrap();
        assert!(
            (total_cost - 0.5).abs() < 1e-9,
            "只应计 proxy 行费用: {total_cost}"
        );
        Ok(())
    }

    #[test]
    fn test_resync_never_downgrades_output_tokens() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session.jsonl");

        let final_line = claude_line("msg_mono", 1349, Some("end_turn"), "2026-04-05T12:00:30Z");
        fs::write(&file, format!("{final_line}\n")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        let (_, final_cost, _, _) = claude_row(&db, "session:msg_mono")?;

        // 之后出现同 id 的更小 output 行：不得降级
        let snapshot = claude_line("msg_mono", 1, None, "2026-04-05T12:00:00Z");
        append(&file, &format!("{snapshot}\n"));
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_file(&db, &file)?, (0, 1));

        let (output, cost, _, _) = claude_row(&db, "session:msg_mono")?;
        assert_eq!(output, 1349);
        assert_eq!(cost, final_cost);
        Ok(())
    }

    #[test]
    fn test_update_never_touches_foreign_data_source() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session.jsonl");

        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES ('session:msg_x', 'p1', 'claude', ?1, ?1, 3, 1, 5000, 10000,
                          '0.01', 100, 200, 1000, 'proxy')",
                [SONNET],
            )?;
        }

        let final_line = claude_line("msg_x", 1349, Some("end_turn"), "2026-04-05T12:00:30Z");
        fs::write(&file, format!("{final_line}\n")).unwrap();
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_file(&db, &file)?, (0, 1));

        let (output, cost, created_at, data_source) = claude_row(&db, "session:msg_x")?;
        assert_eq!(
            (output, cost.as_str(), created_at, data_source.as_str()),
            (1, "0.01", 1000, "proxy"),
            "他源行必须保持原样"
        );
        Ok(())
    }

    #[test]
    fn test_parse_usage_from_jsonl_line() {
        let line = r#"{"type":"assistant","message":{"id":"msg_test123","model":"claude-opus-4-6","usage":{"input_tokens":3,"output_tokens":150,"cache_read_input_tokens":5000,"cache_creation_input_tokens":10000},"stop_reason":"end_turn"},"timestamp":"2026-04-05T12:00:00Z","sessionId":"session-abc"}"#;

        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(
            value.get("type").and_then(|t| t.as_str()),
            Some("assistant")
        );

        let message = value.get("message").unwrap();
        let usage = message.get("usage").unwrap();

        assert_eq!(usage.get("input_tokens").unwrap().as_u64().unwrap(), 3);
        assert_eq!(usage.get("output_tokens").unwrap().as_u64().unwrap(), 150);
        assert_eq!(
            usage
                .get("cache_read_input_tokens")
                .unwrap()
                .as_u64()
                .unwrap(),
            5000
        );
        assert_eq!(
            usage
                .get("cache_creation_input_tokens")
                .unwrap()
                .as_u64()
                .unwrap(),
            10000
        );
        assert_eq!(
            message.get("stop_reason").unwrap().as_str().unwrap(),
            "end_turn"
        );
    }

    #[test]
    fn test_dedup_by_message_id() {
        // 同一个 message.id 有多条，应该取 stop_reason 有值的那条
        let mut messages: HashMap<String, ParsedAssistantUsage> = HashMap::new();

        // 中间条目（无 stop_reason）
        let intermediate = ParsedAssistantUsage {
            message_id: "msg_1".to_string(),
            model: "claude-opus-4-6".to_string(),
            input_tokens: 3,
            output_tokens: 26,
            cache_read_tokens: 5000,
            cache_creation_tokens: 10000,
            stop_reason: None,
            timestamp: Some("2026-04-05T12:00:00Z".to_string()),
            session_id: None,
        };
        messages.insert("msg_1".to_string(), intermediate);

        // 最终条目（有 stop_reason）
        let final_entry = ParsedAssistantUsage {
            message_id: "msg_1".to_string(),
            model: "claude-opus-4-6".to_string(),
            input_tokens: 3,
            output_tokens: 1349,
            cache_read_tokens: 5000,
            cache_creation_tokens: 10000,
            stop_reason: Some("end_turn".to_string()),
            timestamp: Some("2026-04-05T12:00:00Z".to_string()),
            session_id: None,
        };

        // 应该替换
        let should_replace = final_entry.stop_reason.is_some()
            && messages.get("msg_1").unwrap().stop_reason.is_none();
        assert!(should_replace);

        messages.insert("msg_1".to_string(), final_entry);
        assert_eq!(messages.get("msg_1").unwrap().output_tokens, 1349);
    }

    #[test]
    fn test_insert_claude_session_skips_matching_proxy_log() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                rusqlite::params![
                    "proxy-different-id",
                    "openai-compatible",
                    "claude",
                    "claude-sonnet-4-5",
                    "claude-sonnet-4-5",
                    100,
                    20,
                    10,
                    5,
                    "0.10",
                    100,
                    200,
                    1000,
                    "proxy"
                ],
            )?;
        }

        let msg = ParsedAssistantUsage {
            message_id: "msg_1".to_string(),
            model: "claude-sonnet-4-5".to_string(),
            input_tokens: 100,
            output_tokens: 20,
            cache_read_tokens: 10,
            cache_creation_tokens: 5,
            stop_reason: Some("end_turn".to_string()),
            timestamp: Some("1970-01-01T00:16:45Z".to_string()),
            session_id: Some("session-1".to_string()),
        };

        let stats = write_session_rows_batched(
            &db,
            &session_usage_store::CLAUDE,
            &[claude_session_row("session:msg_1", &msg)],
            None,
        )?;
        assert_eq!((stats.imported(), stats.skipped), (0, 1));

        let conn = lock_conn!(db.conn);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 1);

        Ok(())
    }

    #[test]
    fn test_collect_jsonl_files_includes_subagents() {
        let tmp = std::env::temp_dir().join(format!("cc-switch-test-{}", uuid::Uuid::new_v4()));
        let project = tmp.join("project");
        let session_dir = project.join("test-session");
        let subagents_dir = session_dir.join("subagents");
        fs::create_dir_all(&subagents_dir).unwrap();

        fs::write(project.join("main.jsonl"), "{}").unwrap();
        fs::write(subagents_dir.join("agent-abc.jsonl"), "{}").unwrap();

        let files = collect_jsonl_files(&tmp);
        assert_eq!(files.len(), 2);
        let paths: Vec<String> = files
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        assert!(paths.iter().any(|p| p.contains("main.jsonl")));
        assert!(paths.iter().any(|p| p.contains("agent-abc.jsonl")));

        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn test_collect_jsonl_files_includes_workflow_subagents() {
        // Claude Code Workflow 把子 agent transcript 嵌在
        // 项目/SESSION_ID/subagents/workflows/wf_<ID>/ 下，比普通子 agent 深一层。
        let tmp = std::env::temp_dir().join(format!("cc-switch-test-{}", uuid::Uuid::new_v4()));
        let project = tmp.join("project");
        let session_dir = project.join("test-session");
        let subagents_dir = session_dir.join("subagents");
        let wf_dir = subagents_dir.join("workflows").join("wf_test123");
        fs::create_dir_all(&wf_dir).unwrap();

        fs::write(project.join("main.jsonl"), "{}").unwrap();
        fs::write(subagents_dir.join("agent-plain.jsonl"), "{}").unwrap();
        fs::write(wf_dir.join("agent-wf.jsonl"), "{}").unwrap();
        // journal.jsonl 也会被收集，但解析时因无 assistant 行而产出 0 条
        fs::write(wf_dir.join("journal.jsonl"), "{}").unwrap();

        let files = collect_jsonl_files(&tmp);
        let paths: Vec<String> = files
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();

        // 主会话 + 普通子 agent + Workflow 子 agent(agent-wf + journal) = 4
        assert_eq!(files.len(), 4);
        assert!(paths.iter().any(|p| p.contains("main.jsonl")));
        assert!(paths.iter().any(|p| p.contains("agent-plain.jsonl")));
        assert!(
            paths.iter().any(|p| p.contains("agent-wf.jsonl")),
            "Workflow 子 agent transcript 必须被收集"
        );

        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn test_sync_imports_billable_message_without_stop_reason() -> Result<(), AppError> {
        // 回归：stop_reason 缺失但有真实 cache/input 成本的 message（Workflow /
        // 子 agent 常见的「只有 message_start 快照、没写最终块」形态）必须被计入，
        // 不能因缺 stop_reason 或 output==0 而整条丢弃；全 0 token 的占位行仍应跳过。
        let db = Database::memory()?;
        let tmp = std::env::temp_dir().join(format!("cc-switch-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("agent-wf.jsonl");

        // 第一行：无 stop_reason、output=1，但 cache_read/cache_creation 很大 → 应导入
        // 第二行：全部 token 为 0 → 应跳过（无计费意义）
        let billable = r#"{"type":"assistant","message":{"id":"msg_nostop","model":"claude-opus-4-8","usage":{"input_tokens":2,"output_tokens":1,"cache_read_input_tokens":48719,"cache_creation_input_tokens":2061}},"timestamp":"2026-06-07T13:01:23Z","sessionId":"session-wf"}"#;
        let empty = r#"{"type":"assistant","message":{"id":"msg_empty","model":"claude-opus-4-8","usage":{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"timestamp":"2026-06-07T13:01:24Z","sessionId":"session-wf"}"#;
        fs::write(&file, format!("{billable}\n{empty}\n")).unwrap();

        let (imported, _skipped) = sync_single_file(&db, &file)?;
        assert_eq!(
            imported, 1,
            "有 cache 成本但无 stop_reason 的 message 必须被导入"
        );

        let conn = lock_conn!(db.conn);
        let cache_read: i64 = conn.query_row(
            "SELECT cache_read_tokens FROM proxy_request_logs WHERE request_id = 'session:msg_nostop'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(cache_read, 48719, "cache_read 必须被完整记录");
        let empty_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'session:msg_empty')",
            [],
            |row| row.get(0),
        )?;
        assert!(!empty_exists, "全 0 token 的 message 应被跳过");
        drop(conn);

        fs::remove_dir_all(&tmp).ok();
        Ok(())
    }

    /// 写一个含 `count` 条不同 message.id 的 Claude 会话文件。
    fn write_bulk_claude_file(path: &Path, count: usize) {
        let mut content = String::new();
        for index in 0..count {
            content.push_str(&claude_line(
                &format!("msg_{index:05}"),
                10,
                Some("end_turn"),
                "2026-04-05T12:00:00Z",
            ));
            content.push('\n');
        }
        fs::write(path, content).unwrap();
        set_mtime_secs(path, 1_900_000_000);
    }

    #[test]
    fn test_transient_db_error_does_not_advance_offset() -> Result<(), AppError> {
        use super::test_support::{
            allow_db_growth, distinct_request_id_count, freeze_db_growth, request_log_count,
        };

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let projects = tmp.path().join("projects");
        let project = projects.join("project-a");
        fs::create_dir_all(&project).unwrap();
        let file = project.join("bulk.jsonl");
        let file_key = file.to_string_lossy().to_string();
        write_bulk_claude_file(&file, 2_000);

        // 数据库无法再增长：写入以 SQLITE_FULL 失败（瞬时错误）
        freeze_db_growth(&db)?;
        let failed = sync_claude_projects_dir(&db, &projects)?;
        assert_eq!(failed.errors.len(), 1, "errors: {:?}", failed.errors);
        assert_eq!(failed.imported, 0);
        assert_eq!(
            get_sync_state(&db, &file_key)?,
            (0, 0),
            "瞬时错误不得推进同步进度"
        );
        assert!(request_log_count(&db)? < 2_000);

        // 恢复后重新同步：每行恰好导入一次
        allow_db_growth(&db)?;
        let retried = sync_claude_projects_dir(&db, &projects)?;
        assert!(retried.errors.is_empty(), "errors: {:?}", retried.errors);
        assert_eq!(request_log_count(&db)?, 2_000);
        assert_eq!(distinct_request_id_count(&db)?, 2_000);
        assert_eq!(get_sync_state(&db, &file_key)?.1, 2_000);

        // 再同步一次：文件未变化，什么都不做
        let again = sync_claude_projects_dir(&db, &projects)?;
        assert_eq!((again.imported, again.skipped), (0, 0));
        Ok(())
    }

    #[test]
    fn test_deterministic_row_error_is_skipped_and_offset_advances() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute_batch(
                "CREATE TRIGGER fail_bad_row BEFORE INSERT ON proxy_request_logs
                 WHEN NEW.request_id = 'session:msg_bad'
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )?;
        }
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session.jsonl");
        let file_key = file.to_string_lossy().to_string();
        let lines = [
            claude_line("msg_ok1", 10, Some("end_turn"), "2026-04-05T12:00:00Z"),
            claude_line("msg_bad", 20, Some("end_turn"), "2026-04-05T12:01:00Z"),
            claude_line("msg_ok2", 30, Some("end_turn"), "2026-04-05T12:02:00Z"),
        ];
        fs::write(&file, format!("{}\n", lines.join("\n"))).unwrap();
        set_mtime_secs(&file, 1_900_000_000);

        // RAISE(ABORT) 是约束错误而非瞬时错误：只跳过该行
        assert_eq!(sync_single_file(&db, &file)?, (2, 1));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 3, "同步进度必须推进");

        let conn = lock_conn!(db.conn);
        let ids: Vec<String> = conn
            .prepare("SELECT request_id FROM proxy_request_logs ORDER BY request_id")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        assert_eq!(ids, vec!["session:msg_ok1", "session:msg_ok2"]);
        Ok(())
    }

    #[test]
    fn test_bulk_import_commits_in_chunks() -> Result<(), AppError> {
        use super::test_support::{clear_commit_hook, count_commits};
        use std::sync::atomic::Ordering;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("bulk.jsonl");
        write_bulk_claude_file(&file, 1_200);

        let commits = count_commits(&db)?;
        assert_eq!(sync_single_file(&db, &file)?, (1_200, 0));
        let commits = commits.load(Ordering::SeqCst);
        clear_commit_hook(&db)?;

        // ceil(1200/200) = 6 批；同步进度随最后一批提交
        assert!(commits <= 7, "1200 行提交了 {commits} 次");
        assert_eq!(commits, 6);
        assert_eq!(
            get_sync_state(&db, &file.to_string_lossy())?.1,
            1_200,
            "同步进度必须随最后一批写入"
        );
        Ok(())
    }

    #[test]
    fn test_file_import_notifies_once() -> Result<(), AppError> {
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("notify.jsonl");
        write_bulk_claude_file(&file, 100);
        take_notify_count();

        assert_eq!(sync_single_file(&db, &file)?, (100, 0));
        assert_eq!(take_notify_count(), 1, "一个文件只通知一次");

        // 文件变化但没有任何行被写入：不通知
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_file(&db, &file)?, (0, 0));
        assert_eq!(take_notify_count(), 0);
        Ok(())
    }
}

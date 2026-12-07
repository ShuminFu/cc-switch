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
use crate::proxy::usage::calculator::{CostCalculator, ModelPricing};
use crate::proxy::usage::parser::TokenUsage;
use crate::services::usage_stats::{
    effective_usage_log_filter, find_existing_row, find_model_pricing,
    has_matching_proxy_usage_log, session_day_already_rolled_up, session_snapshot_supersedes,
    update_session_snapshot, DedupKey, SessionCosts,
};
use rusqlite::Connection;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const CLAUDE_SESSION_DATA_SOURCE: &str = "session_log";

/// 会话文件的待写入行每个事务最多写入的行数。
///
/// 整份文件在少量事务内落库，免去逐行提交的开销；块与块之间释放数据库锁，
/// 首次同步大量历史日志时代理与界面也不会被长时间阻塞。
pub(crate) const SESSION_WRITE_CHUNK_ROWS: usize = 500;

/// 单个会话文件同步期间的模型定价缓存：键为查价所用的模型名，查不到定价记为 `None`。
pub(crate) type PricingCache = HashMap<String, Option<ModelPricing>>;

#[cfg(test)]
thread_local! {
    /// 本线程上 [`cached_model_pricing`] 未命中缓存、实际查库的次数；按线程计数，
    /// 并行运行的测试互不干扰。
    static PRICING_CACHE_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// 本线程上 [`write_rows_in_chunks`] 通知前端刷新的次数。
    static ROWS_WRITTEN_NOTIFICATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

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

/// 依次同步 Claude / Codex / Gemini / OpenCode 的会话日志并汇总结果。
///
/// Claude 同步失败直接返回错误；其余来源的失败记入 `errors`，不影响已完成的部分。
pub fn sync_all_session_sources(db: &Database) -> Result<SessionSyncResult, AppError> {
    // 同步 Claude 会话日志
    let mut result = sync_claude_session_logs(db)?;

    // 同步 Codex 使用数据
    match crate::services::session_usage_codex::sync_codex_usage(db) {
        Ok(codex_result) => {
            result.imported += codex_result.imported;
            result.skipped += codex_result.skipped;
            result.files_scanned += codex_result.files_scanned;
            result.errors.extend(codex_result.errors);
        }
        Err(e) => {
            result.errors.push(format!("Codex 同步失败: {e}"));
        }
    }

    // 同步 Gemini 使用数据
    match crate::services::session_usage_gemini::sync_gemini_usage(db) {
        Ok(gemini_result) => {
            result.imported += gemini_result.imported;
            result.skipped += gemini_result.skipped;
            result.files_scanned += gemini_result.files_scanned;
            result.errors.extend(gemini_result.errors);
        }
        Err(e) => {
            result.errors.push(format!("Gemini 同步失败: {e}"));
        }
    }

    // 同步 OpenCode 使用数据
    match crate::services::session_usage_opencode::sync_opencode_usage(db) {
        Ok(opencode_result) => {
            result.imported += opencode_result.imported;
            result.skipped += opencode_result.skipped;
            result.files_scanned += opencode_result.files_scanned;
            result.errors.extend(opencode_result.errors);
        }
        Err(e) => {
            result.errors.push(format!("OpenCode 同步失败: {e}"));
        }
    }

    Ok(result)
}

/// 同步 Claude Code 会话日志到使用统计数据库
pub fn sync_claude_session_logs(db: &Database) -> Result<SessionSyncResult, AppError> {
    let projects_dir = get_claude_config_dir().join("projects");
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
    let jsonl_files = collect_jsonl_files(&projects_dir);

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

    let mut line_offset: i64 = 0;
    // 按首次出现的顺序保存消息，分块写库的顺序与文件一致
    let mut messages: Vec<ParsedAssistantUsage> = Vec::new();
    let mut message_index: HashMap<String, usize> = HashMap::new();
    let mut current_session_id: Option<String> = None;

    let mut lines = complete_lines(reader);
    for line in lines.by_ref() {
        line_offset += 1;

        // 跳过已处理的行
        if line_offset <= last_offset {
            continue;
        }

        let Some(line) = line else {
            continue;
        };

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
        let Some(&index) = message_index.get(&msg_id) else {
            message_index.insert(msg_id, messages.len());
            messages.push(parsed);
            continue;
        };
        let existing = &messages[index];
        // 新条目有 stop_reason 而旧条目没有 → 替换；
        // 两个都有或都没有 stop_reason → 取 output_tokens 更大的
        let should_replace = if parsed.stop_reason.is_some() && existing.stop_reason.is_none() {
            true
        } else if parsed.stop_reason.is_some() == existing.stop_reason.is_some() {
            parsed.output_tokens > existing.output_tokens
        } else {
            false
        };

        if should_replace {
            messages[index] = parsed;
        }
    }

    let mut rows: Vec<(String, &ParsedAssistantUsage)> = Vec::with_capacity(messages.len());
    for msg in &messages {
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
        // 主键 + INSERT OR IGNORE 保证一个 message 仍只落库一次，放宽 gate 不会双算。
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
        rows.push((request_id, msg));
    }

    // 同步游标随最后一块一起提交：写入失败时游标不前进，下一轮同步重读本文件
    let synced_modified = synced_modified_nanos(file_modified, lines.stopped_early());
    let mut pricing_cache = PricingCache::new();
    let mut rolled_up_skipped: u32 = 0;
    let counts = write_rows_in_chunks(
        db,
        &rows,
        SESSION_WRITE_CHUNK_ROWS,
        Some((&file_path_str, synced_modified, line_offset)),
        |conn, (request_id, msg)| {
            insert_session_log_entry(
                conn,
                request_id,
                msg,
                &mut pricing_cache,
                &mut rolled_up_skipped,
            )
        },
    );
    log_rolled_up_skips("SESSION-SYNC", &file_path_str, rolled_up_skipped);
    counts
}

/// 以 debug 级别汇总一次同步中因所属本地日已被汇总而跳过的行数（见
/// [`session_day_already_rolled_up`]），避免逐行刷日志。
pub(crate) fn log_rolled_up_skips(tag: &str, source: &str, count: u32) {
    if count > 0 {
        log::debug!("[{tag}] {source}: 跳过 {count} 条所属日期已汇总的用量记录");
    }
}

/// 把一个会话文件的待写入行分块落库，并在最后一块的同一事务里推进该文件的同步游标
/// （`cursor` = (file_path, last_modified, last_line_offset)）。
///
/// 每块至多 `chunk` 行，持锁开一个事务，块与块之间释放锁。`write` 返回 `Ok(true)`
/// 表示确实写入了一行（新插入或快照更新），`Ok(false)` 表示无需写入。任一行或游标
/// 写入出错时回滚当前块并返回该错误：之前已提交的块保留（重试时按 request_id 去重，
/// 是幂等的），游标不前进，下一轮同步会重读整个文件。没有待写入行时仍单独提交游标。
///
/// 返回 (written, skipped)；有行写入时通知前端刷新一次。
pub(crate) fn write_rows_in_chunks<T>(
    db: &Database,
    rows: &[T],
    chunk: usize,
    cursor: Option<(&str, i64, i64)>,
    mut write: impl FnMut(&Connection, &T) -> Result<bool, AppError>,
) -> Result<(u32, u32), AppError> {
    if rows.is_empty() && cursor.is_none() {
        return Ok((0, 0));
    }
    let chunks: Vec<&[T]> = if rows.is_empty() {
        vec![rows]
    } else {
        rows.chunks(chunk.max(1)).collect()
    };
    let last_chunk = chunks.len() - 1;

    let mut written: u32 = 0;
    let mut skipped: u32 = 0;
    let mut outcome = Ok(());
    for (index, chunk_rows) in chunks.into_iter().enumerate() {
        let chunk_cursor = if index == last_chunk { cursor } else { None };
        match write_chunk(db, chunk_rows, chunk_cursor, &mut write) {
            Ok((chunk_written, chunk_skipped)) => {
                written += chunk_written;
                skipped += chunk_skipped;
            }
            Err(e) => {
                outcome = Err(e);
                break;
            }
        }
    }

    // 出错前已提交的块同样需要刷新界面
    if written > 0 {
        #[cfg(test)]
        ROWS_WRITTEN_NOTIFICATIONS.with(|count| count.set(count.get() + 1));
        crate::usage_events::notify_log_recorded();
    }
    outcome.map(|()| (written, skipped))
}

/// 在一个事务里写入一块行（及可选的同步游标）；出错时事务随 `tx` 析构回滚。
fn write_chunk<T>(
    db: &Database,
    rows: &[T],
    cursor: Option<(&str, i64, i64)>,
    write: &mut impl FnMut(&Connection, &T) -> Result<bool, AppError>,
) -> Result<(u32, u32), AppError> {
    let conn = lock_conn!(db.conn);
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| AppError::Database(format!("开启会话日志写入事务失败: {e}")))?;
    let tx_conn: &Connection = &tx;

    let mut written: u32 = 0;
    let mut skipped: u32 = 0;
    for row in rows {
        if write(tx_conn, row)? {
            written += 1;
        } else {
            skipped += 1;
        }
    }
    if let Some((file_path, last_modified, last_offset)) = cursor {
        update_sync_state_on_conn(tx_conn, file_path, last_modified, last_offset)?;
    }

    tx.commit()
        .map_err(|e| AppError::Database(format!("提交会话日志写入事务失败: {e}")))?;
    Ok((written, skipped))
}

/// 带缓存地查找模型定价：同一文件内反复出现的模型（包括查不到定价的模型）只查一次库。
pub(crate) fn cached_model_pricing(
    conn: &Connection,
    cache: &mut PricingCache,
    model: &str,
) -> Option<ModelPricing> {
    if let Some(pricing) = cache.get(model) {
        return pricing.clone();
    }
    #[cfg(test)]
    PRICING_CACHE_MISSES.with(|count| count.set(count.get() + 1));
    let pricing = find_model_pricing(conn, model);
    cache.insert(model.to_string(), pricing.clone());
    pricing
}

/// 会话日志行的 `created_at`（秒）：RFC3339 时间戳缺失或无法解析时取当前时间。
pub(crate) fn session_created_at(timestamp: Option<&str>) -> i64 {
    timestamp
        .and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok())
        .map(|dt| dt.timestamp())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        })
}

/// 逐行读取 JSONL，只产出以 `\n` 结尾的完整行。
///
/// 会话日志由外部进程持续追加，后台同步可能恰好读到写了一半的最后一行；
/// `BufRead::lines` 会把这段残片当作完整行返回，使行游标越过它，补全后
/// 便再也不会被导入。这里在 EOF 处丢弃没有换行符的残片（也不计入行号），
/// 等下次同步它写完整后再读取。
///
/// 每个完整行产出一项：去掉结尾 `\n` / `\r\n` 后的文本；字节不是合法
/// UTF-8 时产出 `None`（仍占一个行号）。遇到 I/O 错误时停止。迭代结束后
/// 可用 [`CompleteLines::stopped_early`] 判断文件是否还有没读完的尾部，
/// 并配合 [`synced_modified_nanos`] 让下一轮同步重读。
pub(crate) fn complete_lines<R: BufRead>(reader: R) -> CompleteLines<R> {
    CompleteLines {
        reader,
        buf: Vec::new(),
        stopped_early: false,
    }
}

/// [`complete_lines`] 返回的迭代器。
pub(crate) struct CompleteLines<R> {
    reader: R,
    buf: Vec<u8>,
    stopped_early: bool,
}

impl<R> CompleteLines<R> {
    /// 迭代是否在读完文件前停下：EOF 处留有没有换行符的残片，或遇到 I/O 错误。
    pub(crate) fn stopped_early(&self) -> bool {
        self.stopped_early
    }
}

impl<R: BufRead> Iterator for CompleteLines<R> {
    type Item = Option<String>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped_early {
            return None;
        }
        self.buf.clear();
        match self.reader.read_until(b'\n', &mut self.buf) {
            Ok(0) => None,
            Ok(_) if self.buf.last() != Some(&b'\n') => {
                self.stopped_early = true;
                None
            }
            Err(_) => {
                self.stopped_early = true;
                None
            }
            Ok(_) => {
                self.buf.pop();
                if self.buf.last() == Some(&b'\r') {
                    self.buf.pop();
                }
                Some(std::str::from_utf8(&self.buf).ok().map(str::to_owned))
            }
        }
    }
}

/// 尾部残片仍可能被补全的时间窗口（以文件 mtime 距今计算）。
const PARTIAL_TAIL_RETRY_WINDOW_NANOS: i64 = 10 * 60 * 1_000_000_000;

/// 本轮同步应记入 `session_log_sync.last_modified` 的值。
///
/// 写入方的一次 write() 在拷贝数据之前就已更新 mtime，因此读到写了一半的
/// 尾行时，这一行补全后 mtime 通常不会再变。若照常记录本次 mtime，补全的
/// 行要等文件下次被修改才会被读到，会话的最后一行可能永远等不到。所以文件
/// 没读完且 mtime 仍在窗口内时，记录比本次 mtime 小 1 的值，让下一轮同步
/// 重读；长期不以换行结尾的文件（例如写入方崩溃留下的残片）超出窗口后照常
/// 记录，不再每轮重读。
pub(crate) fn synced_modified_nanos(file_modified: i64, stopped_early: bool) -> i64 {
    if !stopped_early {
        return file_modified;
    }
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    if now.saturating_sub(file_modified) < PARTIAL_TAIL_RETRY_WINDOW_NANOS {
        file_modified.saturating_sub(1)
    } else {
        file_modified
    }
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
    update_sync_state_on_conn(&conn, file_path, last_modified, last_offset)
}

/// 在调用方已持有的连接（或事务）上写入 session_log_sync 同步进度。
pub(crate) fn update_sync_state_on_conn(
    conn: &Connection,
    file_path: &str,
    last_modified: i64,
    last_offset: i64,
) -> Result<(), AppError> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    conn.execute(
        "INSERT OR REPLACE INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![file_path, last_modified, last_offset, now],
    )
    .map_err(|e| AppError::Database(format!("更新同步状态失败: {e}")))?;
    Ok(())
}

/// 在调用方的事务内插入单条会话日志到 proxy_request_logs，或用更完整的快照更新
/// 已导入的同一消息。
///
/// 返回 true 表示确实新插入或更新了一行，false 表示已存在（无需变更）、与 proxy
/// 日志重复，或所属本地日已被汇总（此时额外累加 `rolled_up_skipped`）。
fn insert_session_log_entry(
    conn: &Connection,
    request_id: &str,
    msg: &ParsedAssistantUsage,
    pricing_cache: &mut PricingCache,
    rolled_up_skipped: &mut u32,
) -> Result<bool, AppError> {
    let created_at = session_created_at(msg.timestamp.as_deref());

    let dedup_key = DedupKey {
        app_type: "claude",
        model: &msg.model,
        input_tokens: msg.input_tokens,
        output_tokens: msg.output_tokens,
        cache_read_tokens: msg.cache_read_tokens,
        cache_creation_tokens: msg.cache_creation_tokens,
        created_at,
    };
    // 同一消息的 usage 可能跨两次同步才写完（message_start 中间快照在前、
    // 最终 usage 在后）：已落库的本来源行遇到更完整的快照时原地更新，
    // 其余已存在的行（含 proxy 行）一律跳过。
    let existing = find_existing_row(conn, request_id)?;
    if let Some(row) = &existing {
        if !session_snapshot_supersedes(row, &dedup_key, CLAUDE_SESSION_DATA_SOURCE) {
            return Ok(false);
        }
    } else if session_day_already_rolled_up(conn, dedup_key.app_type, created_at)? {
        *rolled_up_skipped += 1;
        return Ok(false);
    } else if has_matching_proxy_usage_log(conn, &dedup_key)? {
        return Ok(false);
    }

    // 计算费用
    let usage = TokenUsage {
        input_tokens: msg.input_tokens,
        output_tokens: msg.output_tokens,
        cache_read_tokens: msg.cache_read_tokens,
        cache_creation_tokens: msg.cache_creation_tokens,
        model: Some(msg.model.clone()),
        message_id: None,
    };

    let costs = SessionCosts::from_breakdown(
        cached_model_pricing(conn, pricing_cache, &msg.model)
            .map(|p| CostCalculator::calculate(&usage, &p, Decimal::from(1))),
    );

    if existing.is_some() {
        return update_session_snapshot(
            conn,
            request_id,
            CLAUDE_SESSION_DATA_SOURCE,
            &dedup_key,
            &costs,
        );
    }

    let inserted_rows = conn
        .execute(
            "INSERT OR IGNORE INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
            latency_ms, first_token_ms, status_code, error_message, session_id,
            provider_type, is_streaming, cost_multiplier, created_at, data_source
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
            rusqlite::params![
                request_id,
                "_session",         // provider_id: 标记为会话来源
                "claude",           // app_type
                msg.model,
                msg.model,          // request_model = model
                msg.input_tokens,
                msg.output_tokens,
                msg.cache_read_tokens,
                msg.cache_creation_tokens,
                costs.input,
                costs.output,
                costs.cache_read,
                costs.cache_creation,
                costs.total,
                0i64,               // latency_ms: 会话日志无此数据
                Option::<i64>::None, // first_token_ms
                200i64,             // status_code: 会话日志中的请求只要产生计费 token 即视为成功
                Option::<String>::None, // error_message
                msg.session_id,
                Some("session_log"), // provider_type
                1i64,               // is_streaming: Claude Code 通常使用流式
                "1.0",              // cost_multiplier
                created_at,
                CLAUDE_SESSION_DATA_SOURCE,
            ],
        )
        .map_err(|e| AppError::Database(format!("插入会话日志失败: {e}")))?;

    Ok(inserted_rows > 0)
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

/// 测试用：`days_ago` 天前的本地正午。汇总按本地日划分，正午离日界足够远。
#[cfg(test)]
pub(crate) fn local_noon_days_ago(days_ago: i64) -> chrono::DateTime<chrono::Local> {
    use chrono::TimeZone;
    let day = chrono::Local::now().date_naive() - chrono::Duration::days(days_ago);
    let noon = day.and_hms_opt(12, 0, 0).expect("valid noon");
    chrono::Local
        .from_local_datetime(&noon)
        .earliest()
        .expect("local noon exists")
}

/// 测试用：全时间范围的用量汇总（明细 + 日汇总），序列化后便于整体比较。
#[cfg(test)]
pub(crate) fn full_usage_summary(db: &Database) -> Result<serde_json::Value, AppError> {
    let summary = db.get_usage_summary(None, None, None, None, None)?;
    Ok(serde_json::to_value(summary).expect("serialize usage summary"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn collect_lines(bytes: &[u8]) -> Vec<Option<String>> {
        complete_lines(bytes).collect()
    }

    fn assistant_line(msg_id: &str, output_tokens: u32, stop_reason: Option<&str>) -> String {
        serde_json::json!({
            "type": "assistant",
            "message": {
                "id": msg_id,
                "model": "claude-sonnet-4-5",
                "usage": {
                    "input_tokens": 3,
                    "output_tokens": output_tokens,
                    "cache_read_input_tokens": 5000,
                    "cache_creation_input_tokens": 10000
                },
                "stop_reason": stop_reason
            },
            "timestamp": "2026-06-07T13:01:23Z",
            "sessionId": "session-partial"
        })
        .to_string()
    }

    fn append(path: &Path, contents: &str) {
        fs::OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(contents.as_bytes())
            .unwrap();
    }

    fn write_lines(path: &Path, lines: impl IntoIterator<Item = String>) {
        let contents: String = lines.into_iter().map(|line| line + "\n").collect();
        fs::write(path, contents).unwrap();
    }

    /// 与同步路径一致：在事务内调用逐行写入函数。
    fn insert_in_transaction(
        db: &Database,
        request_id: &str,
        msg: &ParsedAssistantUsage,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(db.conn);
        let tx = conn.unchecked_transaction()?;
        let written =
            insert_session_log_entry(&tx, request_id, msg, &mut PricingCache::new(), &mut 0)?;
        tx.commit()?;
        Ok(written)
    }

    /// 统计数据库连接此后的事务提交次数。
    fn count_commits(db: &Database) -> Result<Arc<AtomicUsize>, AppError> {
        let commits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&commits);
        lock_conn!(db.conn).commit_hook(Some(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            false
        }));
        Ok(commits)
    }

    /// 统计此后对 proxy_request_logs 的 INSERT / UPDATE 行数。
    fn count_log_writes(db: &Database) -> Result<impl Fn() -> i64 + '_, AppError> {
        lock_conn!(db.conn).execute_batch(
            "CREATE TEMP TABLE log_writes (n INTEGER NOT NULL);
             INSERT INTO log_writes VALUES (0);
             CREATE TEMP TRIGGER count_log_inserts AFTER INSERT ON proxy_request_logs
             BEGIN UPDATE log_writes SET n = n + 1; END;
             CREATE TEMP TRIGGER count_log_updates AFTER UPDATE ON proxy_request_logs
             BEGIN UPDATE log_writes SET n = n + 1; END;",
        )?;
        Ok(move || {
            db.conn
                .lock()
                .expect("lock db")
                .query_row("SELECT n FROM log_writes", [], |row| row.get(0))
                .expect("read log write count")
        })
    }

    fn written_notifications() -> usize {
        ROWS_WRITTEN_NOTIFICATIONS.with(|count| count.get())
    }

    fn session_row_count(db: &Database) -> Result<i64, AppError> {
        Ok(lock_conn!(db.conn).query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'session_log'",
            [],
            |row| row.get(0),
        )?)
    }

    /// 文件系统 mtime 精度有限，显式把 mtime 推到未来，确保下一次同步不会被
    /// 「文件未变化」短路。
    fn bump_mtime(path: &Path, secs: u64) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(secs))
            .unwrap();
    }

    fn stored_output_tokens(db: &Database, request_id: &str) -> Result<Vec<i64>, AppError> {
        let conn = lock_conn!(db.conn);
        let mut stmt =
            conn.prepare("SELECT output_tokens FROM proxy_request_logs WHERE request_id = ?1")?;
        let rows = stmt
            .query_map([request_id], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    #[test]
    fn complete_lines_empty_input() {
        assert!(collect_lines(b"").is_empty());
    }

    #[test]
    fn complete_lines_strips_lf_and_crlf() {
        assert_eq!(
            collect_lines(b"first\r\nsecond\n\n"),
            vec![
                Some("first".to_string()),
                Some("second".to_string()),
                Some(String::new())
            ]
        );
    }

    #[test]
    fn complete_lines_skips_unterminated_last_line() {
        assert_eq!(
            collect_lines(b"done\n{\"type\":\"assis"),
            vec![Some("done".to_string())]
        );
        assert!(collect_lines(b"no newline at all").is_empty());
    }

    #[test]
    fn complete_lines_reports_whether_it_stopped_early() {
        let mut lines = complete_lines(&b"done\n{\"type\":\"assis"[..]);
        assert_eq!(lines.by_ref().count(), 1);
        assert!(lines.stopped_early());

        let mut lines = complete_lines(&b"done\nnext\n"[..]);
        assert_eq!(lines.by_ref().count(), 2);
        assert!(!lines.stopped_early());
    }

    #[test]
    fn synced_modified_nanos_rereads_recent_partial_tail_only() {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as i64;
        let hour_ago = now - 3_600 * 1_000_000_000;

        assert_eq!(synced_modified_nanos(now, false), now);
        assert_eq!(synced_modified_nanos(now, true), now - 1);
        // 长期未补全的残片不再每轮重读
        assert_eq!(synced_modified_nanos(hour_ago, true), hour_ago);
    }

    #[test]
    fn complete_lines_yields_none_for_invalid_utf8() {
        assert_eq!(
            collect_lines(b"a\n\xff\xfe\nb\n"),
            vec![Some("a".to_string()), None, Some("b".to_string())]
        );
    }

    #[test]
    fn test_sync_does_not_consume_partial_trailing_line() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        let file_key = file.to_string_lossy().to_string();

        let first = assistant_line("msg_first", 40, Some("end_turn"));
        let second = assistant_line("msg_second", 77, Some("end_turn"));
        let (head, tail) = second.split_at(second.len() / 2);
        fs::write(&file, format!("{first}\n{head}")).unwrap();

        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 1);
        assert!(stored_output_tokens(&db, "session:msg_second")?.is_empty());

        append(&file, &format!("{tail}\n"));
        bump_mtime(&file, 10);

        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 2);
        assert_eq!(stored_output_tokens(&db, "session:msg_second")?, vec![77]);
        assert_eq!(stored_output_tokens(&db, "session:msg_first")?, vec![40]);

        Ok(())
    }

    /// 写入方一次 write() 在拷贝数据前就更新了 mtime：读到半行之后，该行补全时
    /// mtime 可能不再变化，下一轮同步仍须读到它。
    #[test]
    fn test_sync_reads_completed_tail_without_mtime_change() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        let file_key = file.to_string_lossy().to_string();
        let set_mtime = |at: SystemTime| {
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        let mtime = SystemTime::now();

        let first = assistant_line("msg_first", 40, Some("end_turn"));
        let second = assistant_line("msg_second", 77, Some("end_turn"));
        let (head, tail) = second.split_at(second.len() / 2);
        fs::write(&file, format!("{first}\n{head}")).unwrap();
        set_mtime(mtime);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        append(&file, &format!("{tail}\n"));
        set_mtime(mtime);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 2);
        assert_eq!(stored_output_tokens(&db, "session:msg_second")?, vec![77]);

        // 文件已完整读完：mtime 不变时不再重读
        assert_eq!(sync_single_file(&db, &file)?, (0, 0));

        Ok(())
    }

    #[test]
    fn test_sync_upgrades_partial_snapshot_on_next_pass() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");

        // 第一次同步只看到 message_start 的中间快照（output 26、无 stop_reason）
        fs::write(
            &file,
            format!("{}\n", assistant_line("msg_stream", 26, None)),
        )
        .unwrap();
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));
        let partial_cost: String = lock_conn!(db.conn).query_row(
            "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'session:msg_stream'",
            [],
            |row| row.get(0),
        )?;

        append(
            &file,
            &format!("{}\n", assistant_line("msg_stream", 1349, Some("end_turn"))),
        );
        bump_mtime(&file, 10);
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        assert_eq!(stored_output_tokens(&db, "session:msg_stream")?, vec![1349]);
        let conn = lock_conn!(db.conn);
        let total_cost: String = conn.query_row(
            "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'session:msg_stream'",
            [],
            |row| row.get(0),
        )?;
        let pricing = find_model_pricing(&conn, "claude-sonnet-4-5").expect("seeded pricing");
        let usage = TokenUsage {
            input_tokens: 3,
            output_tokens: 1349,
            cache_read_tokens: 5000,
            cache_creation_tokens: 10000,
            model: Some("claude-sonnet-4-5".to_string()),
            message_id: None,
        };
        let expected = CostCalculator::calculate(&usage, &pricing, Decimal::from(1));
        assert_eq!(total_cost, expected.total_cost.to_string());
        assert_ne!(total_cost, partial_cost);

        Ok(())
    }

    #[test]
    fn test_sync_never_downgrades_snapshot() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");

        fs::write(
            &file,
            format!("{}\n", assistant_line("msg_final", 1349, Some("end_turn"))),
        )
        .unwrap();
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        // 之后出现的同 id 快照 output 更小：不得覆盖已落库的最终用量
        append(
            &file,
            &format!("{}\n", assistant_line("msg_final", 26, None)),
        );
        bump_mtime(&file, 10);
        assert_eq!(sync_single_file(&db, &file)?, (0, 1));
        assert_eq!(stored_output_tokens(&db, "session:msg_final")?, vec![1349]);

        Ok(())
    }

    #[test]
    fn test_insert_never_modifies_proxy_row_with_same_request_id() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES ('session:msg_clash', 'p1', 'claude', 'claude-sonnet-4-5',
                          'claude-sonnet-4-5', 1, 2, 3, 4, '0.5', 100, 200, 1000, 'proxy')",
                [],
            )?;
        }

        let msg = ParsedAssistantUsage {
            message_id: "msg_clash".to_string(),
            model: "claude-sonnet-4-5".to_string(),
            input_tokens: 10,
            output_tokens: 500,
            cache_read_tokens: 30,
            cache_creation_tokens: 40,
            stop_reason: Some("end_turn".to_string()),
            timestamp: Some("2026-06-07T13:01:23Z".to_string()),
            session_id: None,
        };
        assert!(!insert_in_transaction(&db, "session:msg_clash", &msg)?);

        let conn = lock_conn!(db.conn);
        let row: (i64, i64, String) = conn.query_row(
            "SELECT input_tokens, output_tokens, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'session:msg_clash'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(row, (1, 2, "0.5".to_string()));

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

        let inserted = insert_in_transaction(&db, "session:msg_1", &msg)?;
        assert!(!inserted);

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

    #[test]
    fn chunked_sync_commits_once_per_chunk() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let commits = count_commits(&db)?;
        let notifications = written_notifications();

        let big = temp.path().join("big.jsonl");
        write_lines(
            &big,
            (0..1200).map(|i| assistant_line(&format!("msg_big_{i}"), 10, Some("end_turn"))),
        );
        assert_eq!(sync_single_file(&db, &big)?, (1200, 0));
        assert_eq!(commits.load(Ordering::SeqCst), 3, "500 + 500 + 200 行");
        assert_eq!(get_sync_state(&db, &big.to_string_lossy())?.1, 1200);
        assert_eq!(written_notifications(), notifications + 1);

        // 小文件：行与同步游标在同一次提交里落库
        commits.store(0, Ordering::SeqCst);
        let small = temp.path().join("small.jsonl");
        write_lines(
            &small,
            (0..10).map(|i| assistant_line(&format!("msg_small_{i}"), 10, Some("end_turn"))),
        );
        assert_eq!(sync_single_file(&db, &small)?, (10, 0));
        assert_eq!(commits.load(Ordering::SeqCst), 1);
        assert_eq!(get_sync_state(&db, &small.to_string_lossy())?.1, 10);
        assert_eq!(session_row_count(&db)?, 1210);

        Ok(())
    }

    #[test]
    fn failed_insert_rolls_back_chunk_and_keeps_cursor() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        let file_key = file.to_string_lossy().to_string();

        write_lines(
            &file,
            (0..5).map(|i| assistant_line(&format!("msg_{i}"), 10, Some("end_turn"))),
        );
        assert_eq!(sync_single_file(&db, &file)?, (5, 0));
        let cursor_before = get_sync_state(&db, &file_key)?;

        // 追加 505 条：第一块 500 条，第二块（最后一块）5 条，其中含 msg_boom
        let appended: String = (5..510)
            .map(|i| {
                let id = if i == 507 {
                    "msg_boom".to_string()
                } else {
                    format!("msg_{i}")
                };
                assistant_line(&id, 10, Some("end_turn")) + "\n"
            })
            .collect();
        append(&file, &appended);
        bump_mtime(&file, 10);
        lock_conn!(db.conn).execute_batch(
            "CREATE TRIGGER t BEFORE INSERT ON proxy_request_logs
             WHEN NEW.request_id = 'session:msg_boom'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )?;

        let err = sync_single_file(&db, &file).expect_err("insert failure must surface");
        assert!(err.to_string().contains("boom"), "unexpected error: {err}");
        assert_eq!(get_sync_state(&db, &file_key)?, cursor_before);
        // 已提交的第一块保留，失败的最后一块整体回滚
        assert_eq!(session_row_count(&db)?, 505);
        assert!(stored_output_tokens(&db, "session:msg_506")?.is_empty());

        lock_conn!(db.conn).execute_batch("DROP TRIGGER t;")?;
        assert_eq!(sync_single_file(&db, &file)?, (5, 500));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 510);
        assert_eq!(session_row_count(&db)?, 510);
        assert_eq!(stored_output_tokens(&db, "session:msg_boom")?, vec![10]);

        Ok(())
    }

    #[test]
    fn pricing_miss_cached_per_file() -> Result<(), AppError> {
        const UNPRICED_MODEL: &str = "acme-unpriced-model";
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            assert!(find_model_pricing(&conn, UNPRICED_MODEL).is_none());
        }

        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        write_lines(
            &file,
            (0..50).map(|i| {
                assistant_line(&format!("msg_{i}"), 10, Some("end_turn"))
                    .replace("claude-sonnet-4-5", UNPRICED_MODEL)
            }),
        );

        PRICING_CACHE_MISSES.with(|count| count.set(0));
        assert_eq!(sync_single_file(&db, &file)?, (50, 0));
        assert_eq!(PRICING_CACHE_MISSES.with(|count| count.get()), 1);

        let zero_cost_rows: i64 = lock_conn!(db.conn).query_row(
            "SELECT COUNT(*) FROM proxy_request_logs
             WHERE model = ?1 AND total_cost_usd = '0'",
            [UNPRICED_MODEL],
            |row| row.get(0),
        )?;
        assert_eq!(zero_cost_rows, 50);

        Ok(())
    }

    #[test]
    fn resync_without_new_usage_writes_nothing() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        let file_key = file.to_string_lossy().to_string();
        write_lines(
            &file,
            (0..10).map(|i| assistant_line(&format!("msg_{i}"), 10, Some("end_turn"))),
        );
        assert_eq!(sync_single_file(&db, &file)?, (10, 0));

        let log_writes = count_log_writes(&db)?;
        let notifications = written_notifications();

        // 文件未变化
        assert_eq!(sync_single_file(&db, &file)?, (0, 0));

        // 游标丢失后整份重读：计数来自实际写入结果，而不是尝试次数
        lock_conn!(db.conn).execute("DELETE FROM session_log_sync", [])?;
        assert_eq!(sync_single_file(&db, &file)?, (0, 10));
        assert_eq!(get_sync_state(&db, &file_key)?.1, 10);

        assert_eq!(log_writes(), 0);
        assert_eq!(written_notifications(), notifications);
        assert_eq!(session_row_count(&db)?, 10);

        Ok(())
    }

    /// 带指定 token（input, output, cache_read, cache_creation）与时间的可计费 assistant 行。
    fn usage_line(msg_id: &str, tokens: [u32; 4], at: chrono::DateTime<chrono::Local>) -> String {
        let [input, output, cache_read, cache_creation] = tokens;
        serde_json::json!({
            "type": "assistant",
            "message": {
                "id": msg_id,
                "model": "claude-sonnet-4-5",
                "usage": {
                    "input_tokens": input,
                    "output_tokens": output,
                    "cache_read_input_tokens": cache_read,
                    "cache_creation_input_tokens": cache_creation
                },
                "stop_reason": "end_turn"
            },
            "timestamp": at.to_rfc3339(),
            "sessionId": "session-rollup"
        })
        .to_string()
    }

    #[test]
    fn claude_reimport_after_cursor_loss_does_not_double_count() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        let (old_day, proxy_day, today) = (
            local_noon_days_ago(40),
            local_noon_days_ago(45),
            local_noon_days_ago(0),
        );

        // proxy_day 的会话消息与这条 proxy 日志重复：那天只会有 proxy provider 的汇总行
        lock_conn!(db.conn).execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES ('proxy-twin', 'p1', 'claude', 'claude-sonnet-4-5', 'claude-sonnet-4-5',
                      100, 20, 10, 5, '0.10', 100, 200, ?1, 'proxy')",
            [proxy_day.timestamp()],
        )?;
        write_lines(
            &file,
            [
                usage_line("msg_old", [3, 40, 5000, 10000], old_day),
                usage_line("msg_proxy_twin", [100, 20, 10, 5], proxy_day),
                usage_line("msg_today", [3, 77, 5000, 10000], today),
            ],
        );
        assert_eq!(sync_single_file(&db, &file)?, (2, 1));

        db.rollup_and_prune(30)?;
        let before = full_usage_summary(&db)?;
        assert_eq!(before["totalRequests"], 3);

        // 游标丢失（例如配置目录改变）后整份重读
        lock_conn!(db.conn).execute("DELETE FROM session_log_sync", [])?;
        assert_eq!(sync_single_file(&db, &file)?, (0, 3));

        assert_eq!(full_usage_summary(&db)?, before);
        assert!(stored_output_tokens(&db, "session:msg_old")?.is_empty());
        assert!(stored_output_tokens(&db, "session:msg_proxy_twin")?.is_empty());
        assert_eq!(stored_output_tokens(&db, "session:msg_today")?, vec![77]);

        Ok(())
    }

    #[test]
    fn first_import_of_old_history_still_counted() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.jsonl");
        let old_day = local_noon_days_ago(40);

        // 同一天只有其他 app 的汇总行，不影响 Claude 的首次导入
        lock_conn!(db.conn).execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count)
             VALUES (?1, 'codex', '_codex_session', 'gpt-5.6-sol', 1)",
            [old_day.date_naive().to_string()],
        )?;
        write_lines(
            &file,
            [usage_line("msg_old", [3, 40, 5000, 10000], old_day)],
        );
        assert_eq!(sync_single_file(&db, &file)?, (1, 0));

        assert_eq!(db.rollup_and_prune(30)?, 1);
        let summary = db.get_usage_summary(None, None, Some("claude"), None, None)?;
        assert_eq!(
            (summary.total_requests, summary.total_output_tokens),
            (1, 40)
        );
        let rolled_up: i64 = lock_conn!(db.conn).query_row(
            "SELECT COUNT(*) FROM usage_daily_rollups
             WHERE date = ?1 AND app_type = 'claude' AND provider_id = '_session'",
            [old_day.date_naive().to_string()],
            |row| row.get(0),
        )?;
        assert_eq!(rolled_up, 1);

        Ok(())
    }
}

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
use crate::services::session_usage_writer::{
    created_at_or_now, write_session_usage, SessionUsageRow, UpgradePolicy,
};
use crate::services::usage_stats::effective_usage_log_filter;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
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

/// 全局单飞锁：周期同步与手动同步共享，避免两次全量解析重叠、I/O 翻倍。
static SYNC_ALL_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 依次同步 Claude / Codex / Gemini / OpenCode 的会话用量并汇总结果。
///
/// 阻塞调用（大量文件 I/O 与解析）：请在阻塞线程上调用。已有同步在运行时
/// 立即返回 `None`，不做任何解析。
pub fn sync_all(db: &Database) -> Option<Result<SessionSyncResult, AppError>> {
    sync_all_guarded(&SYNC_ALL_GUARD, || sync_all_unguarded(db))
}

fn sync_all_guarded<T>(guard: &std::sync::Mutex<()>, run: impl FnOnce() -> T) -> Option<T> {
    let _held = match guard.try_lock() {
        Ok(held) => held,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            log::debug!("Session usage sync already running; skipping");
            return None;
        }
    };
    Some(run())
}

fn sync_all_unguarded(db: &Database) -> Result<SessionSyncResult, AppError> {
    // Claude 失败仍继续同步其他来源（各自独立），最后再把 Claude 的错误返回
    let (mut result, claude_error) = match sync_claude_session_logs(db) {
        Ok(result) => (result, None),
        Err(e) => (
            SessionSyncResult {
                imported: 0,
                skipped: 0,
                files_scanned: 0,
                errors: Vec::new(),
            },
            Some(e),
        ),
    };

    type SourceSync = fn(&Database) -> Result<SessionSyncResult, AppError>;
    let others: [(&str, SourceSync); 3] = [
        (
            "Codex",
            crate::services::session_usage_codex::sync_codex_usage,
        ),
        (
            "Gemini",
            crate::services::session_usage_gemini::sync_gemini_usage,
        ),
        (
            "OpenCode",
            crate::services::session_usage_opencode::sync_opencode_usage,
        ),
    ];
    for (name, sync) in others {
        match sync(db) {
            Ok(part) => {
                result.imported += part.imported;
                result.skipped += part.skipped;
                result.files_scanned += part.files_scanned;
                result.errors.extend(part.errors);
            }
            Err(e) => result.errors.push(format!("{name} 同步失败: {e}")),
        }
    }

    if let Err(e) = prune_missing_sync_rows(db) {
        result.errors.push(format!("清理同步状态失败: {e}"));
    }

    match claude_error {
        Some(e) => Err(e),
        None => Ok(result),
    }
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
    let cursor = get_sync_cursor(db, &file_path_str)?;

    // 文件未变化则跳过
    if file_modified <= cursor.last_modified {
        return Ok((0, 0));
    }

    // 从上次完整行之后的字节偏移开始增量解析；未写完的末行留到下次（CCS-143）
    let (start_byte, start_line, _) = resume_point(file_path, &cursor, metadata.len())?;
    let mut reader = CompleteLineReader::open(file_path, start_byte, start_line)
        .map_err(|e| AppError::Config(format!("无法打开文件: {e}")))?;

    let mut messages: HashMap<String, ParsedAssistantUsage> = HashMap::new();
    let mut current_session_id: Option<String> = None;

    while let Some(line) = reader
        .next_line()
        .map_err(|e| AppError::Config(format!("读取文件失败: {e}")))?
    {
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

    // 写入数据库：整个文件的新行与同步进度在同一个事务中提交（CCS-150），
    // 而不是每行一次自动提交 + 一次锁往返。
    let mut imported: u32 = 0;
    let mut skipped: u32 = 0;

    let conn = lock_conn!(db.conn);
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| AppError::Database(format!("启动会话导入事务失败: {e}")))?;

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

        match insert_session_log_entry(&tx, &request_id, msg) {
            Ok(true) => imported += 1,
            Ok(false) => skipped += 1,
            Err(e) => {
                log::warn!("[SESSION-SYNC] 插入失败 ({}): {e}", msg.message_id);
                skipped += 1;
            }
        }
    }

    // 更新同步状态
    save_sync_cursor_on(
        &tx,
        &file_path_str,
        &SyncCursor {
            last_modified: file_modified,
            line_offset: reader.line_no,
            byte_offset: Some(reader.pos as i64),
            parser_state: None,
            fingerprint: file_fingerprint(file_path),
        },
    )?;
    tx.commit()
        .map_err(|e| AppError::Database(format!("提交会话导入事务失败: {e}")))?;
    drop(conn);

    if imported > 0 {
        crate::usage_events::notify_log_recorded();
    }

    Ok((imported, skipped))
}

/// Where a session file was last read up to (CCS-143).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SyncCursor {
    pub last_modified: i64,
    /// Complete lines consumed so far.
    pub line_offset: i64,
    /// Byte offset just past the last complete line; `None` for a row written
    /// by an older version (only `line_offset` is known).
    pub byte_offset: Option<i64>,
    /// Source-specific state needed to resume at `byte_offset` (Codex).
    pub parser_state: Option<String>,
    /// [`file_fingerprint`] when the cursor was saved; a different value means
    /// the file was replaced (possibly by a longer one) and is re-read.
    pub fingerprint: Option<String>,
}

/// Bytes of the first line hashed by [`file_fingerprint`].
const FINGERPRINT_PREFIX_LEN: usize = 4096;

/// Short hash of the file's first line (at most [`FINGERPRINT_PREFIX_LEN`]
/// bytes). `None` while the first line is still incomplete or unreadable.
pub(crate) fn file_fingerprint(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; FINGERPRINT_PREFIX_LEN];
    let mut len = 0;
    while len < buf.len() {
        let n = file.read(&mut buf[len..]).ok()?;
        if n == 0 {
            break;
        }
        len += n;
    }
    let head = &buf[..len];
    let line = match head.iter().position(|&b| b == b'\n') {
        Some(end) => &head[..end],
        None if len == FINGERPRINT_PREFIX_LEN => head,
        None => return None,
    };
    let digest = Sha256::digest(line);
    Some(digest[..8].iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) fn get_sync_cursor(db: &Database, file_path: &str) -> Result<SyncCursor, AppError> {
    let conn = lock_conn!(db.conn);
    let row = conn.query_row(
        "SELECT last_modified, last_line_offset, last_byte_offset, parser_state,
                first_line_fingerprint
         FROM session_log_sync WHERE file_path = ?1",
        rusqlite::params![file_path],
        |r| {
            Ok(SyncCursor {
                last_modified: r.get(0)?,
                line_offset: r.get(1)?,
                byte_offset: r.get(2)?,
                parser_state: r.get(3)?,
                fingerprint: r.get(4)?,
            })
        },
    );
    match row {
        Ok(cursor) => Ok(cursor),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(SyncCursor::default()),
        Err(e) => Err(AppError::Database(format!("读取同步状态失败: {e}"))),
    }
}

pub(crate) fn save_sync_cursor(
    db: &Database,
    file_path: &str,
    cursor: &SyncCursor,
) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    save_sync_cursor_on(&conn, file_path, cursor)
}

/// [`save_sync_cursor`] on an open connection or transaction.
pub(crate) fn save_sync_cursor_on(
    conn: &rusqlite::Connection,
    file_path: &str,
    cursor: &SyncCursor,
) -> Result<(), AppError> {
    conn.execute(
        "INSERT OR REPLACE INTO session_log_sync
            (file_path, last_modified, last_line_offset, last_synced_at, last_byte_offset,
             parser_state, first_line_fingerprint)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            file_path,
            cursor.last_modified,
            cursor.line_offset,
            crate::services::session_usage_writer::now_secs(),
            cursor.byte_offset,
            cursor.parser_state,
            cursor.fingerprint,
        ],
    )
    .map_err(|e| AppError::Database(format!("更新同步状态失败: {e}")))?;
    Ok(())
}

/// Delete cursors of `.json`/`.jsonl` session files that no longer exist.
pub(crate) fn prune_missing_sync_rows(db: &Database) -> Result<usize, AppError> {
    let paths: Vec<String> = {
        let conn = lock_conn!(db.conn);
        let mut stmt = conn
            .prepare(
                "SELECT file_path FROM session_log_sync
                 WHERE file_path LIKE '%.jsonl' OR file_path LIKE '%.json'",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| AppError::Database(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows
    };
    let missing: Vec<String> = paths
        .into_iter()
        .filter(|p| Path::new(p).is_absolute() && !Path::new(p).exists())
        .collect();
    if missing.is_empty() {
        return Ok(0);
    }
    let conn = lock_conn!(db.conn);
    for p in &missing {
        conn.execute(
            "DELETE FROM session_log_sync WHERE file_path = ?1",
            rusqlite::params![p],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    }
    Ok(missing.len())
}

#[cfg(test)]
thread_local! {
    /// Bytes read by [`CompleteLineReader`] on this thread (tests only).
    pub(crate) static BYTES_READ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Reads only complete (newline-terminated) lines, starting at a byte offset.
/// A trailing line still being written is left for the next sync.
pub(crate) struct CompleteLineReader {
    reader: BufReader<fs::File>,
    /// Byte offset just past the last line returned.
    pub pos: u64,
    /// Number of complete lines consumed, counted from the start of the file.
    pub line_no: i64,
    buf: Vec<u8>,
}

impl CompleteLineReader {
    pub(crate) fn open(path: &Path, pos: u64, line_no: i64) -> std::io::Result<Self> {
        let mut file = fs::File::open(path)?;
        file.seek(SeekFrom::Start(pos))?;
        Ok(Self {
            reader: BufReader::new(file),
            pos,
            line_no,
            buf: Vec::new(),
        })
    }

    /// The next complete line (lossy UTF-8, without the newline), or `None`
    /// at end of file or at an unterminated last line.
    pub(crate) fn next_line(&mut self) -> std::io::Result<Option<String>> {
        self.buf.clear();
        let n = self.reader.read_until(b'\n', &mut self.buf)?;
        #[cfg(test)]
        BYTES_READ.with(|c| c.set(c.get() + n as u64));
        if n == 0 || self.buf.last() != Some(&b'\n') {
            return Ok(None);
        }
        self.pos += n as u64;
        self.line_no += 1;
        let mut line = String::from_utf8_lossy(&self.buf).into_owned();
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
        Ok(Some(line))
    }
}

/// Byte offset after the first `lines` complete lines (legacy cursor
/// conversion). Returns the offset and how many complete lines it covers.
fn byte_offset_after_lines(path: &Path, lines: i64) -> std::io::Result<(u64, i64)> {
    let mut reader = CompleteLineReader::open(path, 0, 0)?;
    while reader.line_no < lines {
        if reader.next_line()?.is_none() {
            break;
        }
    }
    Ok((reader.pos, reader.line_no))
}

/// Where to resume reading `path`: `(byte, line, state_is_valid)`.
///
/// - No cursor: start of file.
/// - Legacy cursor (line count only): convert once by counting newlines; the
///   parser state is not valid, so callers that need it must replay.
/// - File shorter than the stored offset (truncated or replaced): restart.
/// - First line no longer matches the stored fingerprint (replaced by another,
///   possibly longer, file): restart.
pub(crate) fn resume_point(
    path: &Path,
    cursor: &SyncCursor,
    file_len: u64,
) -> Result<(u64, i64, bool), AppError> {
    match cursor.byte_offset {
        Some(offset) if offset >= 0 && (offset as u64) <= file_len => {
            let replaced = offset > 0
                && cursor
                    .fingerprint
                    .as_deref()
                    .is_some_and(|fp| file_fingerprint(path).as_deref() != Some(fp));
            if replaced {
                return Ok((0, 0, false));
            }
            Ok((offset as u64, cursor.line_offset, true))
        }
        Some(_) => Ok((0, 0, false)),
        None if cursor.line_offset > 0 => {
            let (pos, lines) = byte_offset_after_lines(path, cursor.line_offset)
                .map_err(|e| AppError::Config(format!("无法读取文件: {e}")))?;
            Ok((pos, lines, false))
        }
        None => Ok((0, 0, true)),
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
    update_sync_state_on(&conn, file_path, last_modified, last_offset)
}

fn update_sync_state_on(
    conn: &rusqlite::Connection,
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

/// Write one Claude message via the shared writer. Returns `true` when a row
/// was inserted or upgraded (a later, more complete line of the same message).
fn insert_session_log_entry(
    conn: &rusqlite::Connection,
    request_id: &str,
    msg: &ParsedAssistantUsage,
) -> Result<bool, AppError> {
    let row = SessionUsageRow {
        request_id: request_id.to_string(),
        app_type: "claude",
        model: msg.model.clone(),
        input_tokens: msg.input_tokens,
        output_tokens: msg.output_tokens,
        cache_read_tokens: msg.cache_read_tokens,
        cache_creation_tokens: msg.cache_creation_tokens,
        session_id: msg.session_id.clone(),
        created_at: created_at_or_now(msg.timestamp.as_deref()),
        is_final: msg.stop_reason.is_some(),
        reported_total_cost: None,
    };
    Ok(write_session_usage(conn, &row, UpgradePolicy::MoreComplete)?.imported())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_sync_all_returns_immediately_without_running() {
        let guard = std::sync::Mutex::new(());
        let held = guard.lock().unwrap();
        let mut ran = false;
        assert!(sync_all_guarded(&guard, || ran = true).is_none());
        assert!(!ran, "second call must not parse anything");
        drop(held);
        assert_eq!(sync_all_guarded(&guard, || 7), Some(7));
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

        let inserted = insert_session_log_entry(&*lock_conn!(db.conn), "session:msg_1", &msg)?;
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

    /// CCS-150: a session file with N new lines is imported in one commit.
    #[test]
    fn test_sync_single_file_commits_once_per_file() -> Result<(), AppError> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let db = Database::memory()?;
        let tmp = std::env::temp_dir().join(format!("cc-switch-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("session.jsonl");
        let lines: Vec<String> = (0..20)
            .map(|i| {
                format!(
                    r#"{{"type":"assistant","message":{{"id":"msg_{i}","model":"claude-sonnet-4","usage":{{"input_tokens":10,"output_tokens":5}},"stop_reason":"end_turn"}},"timestamp":"2026-06-07T13:01:{:02}Z","sessionId":"s"}}"#,
                    i
                )
            })
            .collect();
        fs::write(&file, lines.join("\n") + "\n").unwrap();

        let commits = Arc::new(AtomicUsize::new(0));
        {
            let counter = commits.clone();
            lock_conn!(db.conn).commit_hook(Some(move || {
                counter.fetch_add(1, Ordering::SeqCst);
                false
            }));
        }
        let (imported, _) = sync_single_file(&db, &file)?;
        lock_conn!(db.conn).commit_hook(None::<fn() -> bool>);

        assert_eq!(imported, 20);
        assert_eq!(
            commits.load(Ordering::SeqCst),
            1,
            "one commit for the whole file"
        );
        fs::remove_dir_all(&tmp).ok();
        Ok(())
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

    const SNAPSHOT_LINE: &str = r#"{"type":"assistant","message":{"id":"msg_up","model":"claude-sonnet-4-5","stop_reason":null,"usage":{"input_tokens":100,"output_tokens":1,"cache_read_input_tokens":10,"cache_creation_input_tokens":5}},"timestamp":"1970-01-01T00:16:45Z","sessionId":"s-up"}"#;
    const FINAL_LINE: &str = r#"{"type":"assistant","message":{"id":"msg_up","model":"claude-sonnet-4-5","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":420,"cache_read_input_tokens":10,"cache_creation_input_tokens":5}},"timestamp":"1970-01-01T00:16:45Z","sessionId":"s-up"}"#;

    fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    fn row_tokens_and_cost(db: &Database, request_id: &str) -> (i64, f64) {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT output_tokens, CAST(total_cost_usd AS REAL) FROM proxy_request_logs WHERE request_id = ?1",
            [request_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }

    /// CCS-142: a row written from the first in-flight snapshot is upgraded
    /// when the message's final line arrives in a later sync.
    #[test]
    fn test_later_sync_upgrades_snapshot_row() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("s.jsonl");
        append(&file, &format!("{SNAPSHOT_LINE}\n"));
        assert_eq!(sync_single_file(&db, &file)?.0, 1);
        let (out_before, cost_before) = row_tokens_and_cost(&db, "session:msg_up");
        assert_eq!(out_before, 1);

        append(&file, &format!("{FINAL_LINE}\n"));
        let (imported, _) = sync_single_file(&db, &file)?;
        assert_eq!(imported, 1, "the upgrade counts as imported");
        let (out_after, cost_after) = row_tokens_and_cost(&db, "session:msg_up");
        assert_eq!(out_after, 420);
        assert!(cost_after > cost_before, "{cost_after} > {cost_before}");

        // Syncing again changes nothing and imports nothing.
        append(&file, "\n");
        assert_eq!(sync_single_file(&db, &file)?.0, 0);
        Ok(())
    }

    /// CCS-142: once upgraded, the session row matches the proxy row and the
    /// dashboard filter stops counting it twice.
    #[test]
    fn test_upgraded_row_is_deduplicated_against_proxy_row() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES ('proxy-1', 'p', 'claude', 'claude-sonnet-4-5', 'claude-sonnet-4-5',
                          100, 420, 10, 5, '0.10', 100, 200, 1005, 'proxy')",
                [],
            )?;
        }
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("s.jsonl");
        append(&file, &format!("{SNAPSHOT_LINE}\n"));
        sync_single_file(&db, &file)?;
        append(&file, &format!("{FINAL_LINE}\n"));
        sync_single_file(&db, &file)?;

        let conn = lock_conn!(db.conn);
        let filter = effective_usage_log_filter("l");
        let counted: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM proxy_request_logs l WHERE {filter}"),
            [],
            |r| r.get(0),
        )?;
        assert_eq!(counted, 1, "only the proxy row is counted");
        Ok(())
    }

    fn assistant_line(id: &str, output: u32, stop: bool) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"id":"{id}","model":"claude-sonnet-4-5","stop_reason":{},"usage":{{"input_tokens":10,"output_tokens":{output},"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}},"timestamp":"2026-07-01T00:00:00Z","sessionId":"s"}}"#,
            if stop { "\"end_turn\"" } else { "null" }
        )
    }

    fn row_exists(db: &Database, request_id: &str) -> bool {
        db.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = ?1)",
                [request_id],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// CCS-143: an unterminated trailing line is not consumed; once completed
    /// it is imported by the next sync.
    #[test]
    fn test_partial_trailing_line_is_imported_once_complete() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("s.jsonl");
        let first = assistant_line("msg_a", 5, true);
        let second = assistant_line("msg_b", 7, true);
        let (head, tail) = second.split_at(second.len() / 2);
        append(&file, &format!("{first}\n{head}"));

        sync_single_file(&db, &file)?;
        assert!(row_exists(&db, "session:msg_a"));
        assert!(!row_exists(&db, "session:msg_b"));
        let cursor = get_sync_cursor(&db, &file.to_string_lossy())?;
        assert_eq!(cursor.byte_offset, Some(first.len() as i64 + 1));
        assert_eq!(cursor.line_offset, 1);

        append(&file, &format!("{tail}\n"));
        sync_single_file(&db, &file)?;
        assert!(row_exists(&db, "session:msg_b"));
        Ok(())
    }

    /// CCS-143: a re-sync after appending reads only the appended bytes.
    #[test]
    fn test_resync_reads_only_appended_bytes() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("big.jsonl");
        let mut body = String::new();
        for i in 0..2000 {
            body.push_str(&assistant_line(&format!("msg_{i}"), 3, true));
            body.push('\n');
        }
        append(&file, &body);
        sync_single_file(&db, &file)?;

        let mut extra = String::new();
        while extra.len() < 1024 {
            extra.push_str(&assistant_line(&format!("msg_x{}", extra.len()), 3, true));
            extra.push('\n');
        }
        append(&file, &extra);
        BYTES_READ.with(|c| c.set(0));
        sync_single_file(&db, &file)?;
        assert_eq!(BYTES_READ.with(|c| c.get()), extra.len() as u64);
        let cursor = get_sync_cursor(&db, &file.to_string_lossy())?;
        assert_eq!(cursor.byte_offset, Some((body.len() + extra.len()) as i64));
        Ok(())
    }

    /// CCS-143: a legacy line-count cursor is converted without re-importing
    /// or skipping lines; a truncated file restarts from the beginning.
    #[test]
    fn test_legacy_cursor_conversion_and_truncation_reset() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("legacy.jsonl");
        let path = file.to_string_lossy().to_string();
        let lines: Vec<String> = (0..3)
            .map(|i| assistant_line(&format!("msg_l{i}"), 4, true))
            .collect();
        append(&file, &format!("{}\n", lines.join("\n")));
        // An older version consumed the first two lines.
        update_sync_state(&db, &path, 1, 2)?;

        let (imported, _) = sync_single_file(&db, &file)?;
        assert_eq!(imported, 1);
        assert!(!row_exists(&db, "session:msg_l0"));
        assert!(row_exists(&db, "session:msg_l2"));
        let cursor = get_sync_cursor(&db, &path)?;
        assert_eq!(cursor.line_offset, 3);
        assert_eq!(
            cursor.byte_offset,
            Some(fs::metadata(&file).unwrap().len() as i64)
        );

        // Truncate and rewrite with one new line: the cursor resets.
        let fresh = assistant_line("msg_new", 4, true);
        fs::write(&file, format!("{fresh}\n")).unwrap();
        sync_single_file(&db, &file)?;
        assert!(row_exists(&db, "session:msg_new"));
        let cursor = get_sync_cursor(&db, &path)?;
        assert_eq!(cursor.byte_offset, Some(fresh.len() as i64 + 1));
        assert_eq!(cursor.line_offset, 1);
        Ok(())
    }

    /// CCS-143: a file replaced by a longer one (same path, different first
    /// line) is re-read from the start instead of resuming mid-file.
    #[test]
    fn test_replaced_by_longer_file_resets_cursor() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("replaced.jsonl");
        let path = file.to_string_lossy().to_string();
        let old = assistant_line("msg_old", 4, true);
        fs::write(&file, format!("{old}\n")).unwrap();
        sync_single_file(&db, &file)?;
        let cursor = get_sync_cursor(&db, &path)?;
        assert!(cursor.fingerprint.is_some());

        let lines: Vec<String> = (0..3)
            .map(|i| assistant_line(&format!("msg_rep{i}"), 4, true))
            .collect();
        let body = format!("{}\n", lines.join("\n"));
        assert!(body.len() > old.len() + 1);
        fs::write(&file, &body).unwrap();
        // Make sure the mtime moves forward even on coarse filesystems.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(later)
            .unwrap();

        let (imported, _) = sync_single_file(&db, &file)?;
        assert_eq!(imported, 3);
        assert!(row_exists(&db, "session:msg_rep0"));
        let cursor = get_sync_cursor(&db, &path)?;
        assert_eq!(cursor.line_offset, 3);
        assert_eq!(cursor.byte_offset, Some(body.len() as i64));
        Ok(())
    }

    #[test]
    fn test_prune_drops_cursors_of_deleted_files() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempfile::tempdir().unwrap();
        let kept = tmp.path().join("kept.jsonl");
        fs::write(&kept, "").unwrap();
        let gone = tmp.path().join("gone.jsonl");
        update_sync_state(&db, &kept.to_string_lossy(), 1, 1)?;
        update_sync_state(&db, &gone.to_string_lossy(), 1, 1)?;
        update_sync_state(&db, "opencode:db:session", 1, 0)?;
        assert_eq!(prune_missing_sync_rows(&db)?, 1);
        assert_eq!(get_sync_state(&db, &kept.to_string_lossy())?.1, 1);
        assert_eq!(get_sync_state(&db, "opencode:db:session")?.0, 1);
        Ok(())
    }

    #[test]
    #[serial_test::serial]
    fn test_sync_download_does_not_cause_session_reimport() -> Result<(), AppError> {
        let _home = crate::test_support::TestHome::new();
        let local = Database::memory()?;
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("session.jsonl");
        let line = r#"{"type":"assistant","message":{"id":"msg_once","model":"claude-opus-4-8","usage":{"input_tokens":10,"output_tokens":5},"stop_reason":"end_turn"},"timestamp":"2026-01-07T13:01:23Z","sessionId":"s1"}"#;
        fs::write(&file, format!("{line}\n")).unwrap();

        let (imported, _) = sync_single_file(&local, &file)?;
        assert_eq!(imported, 1);

        // 模拟 rollup_and_prune 已聚合并删除旧明细：此后只有扫描进度能阻止重复导入
        {
            let conn = lock_conn!(local.conn);
            conn.execute("DELETE FROM proxy_request_logs", [])?;
        }

        // 下载另一台设备的快照（其 session_log_sync 为空）
        let remote = Database::memory()?;
        {
            let conn = lock_conn!(remote.conn);
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote', 'claude', 'Remote', '{}', '{}')",
                [],
            )?;
        }
        local.import_sql_string_for_sync(&remote.export_sql_string_for_sync()?)?;

        let (imported, _) = sync_single_file(&local, &file)?;
        assert_eq!(imported, 0, "unchanged session log must not be re-imported");
        Ok(())
    }
}

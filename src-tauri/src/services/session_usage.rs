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
    effective_usage_log_filter, find_model_pricing, should_skip_session_insert, DedupKey,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 同步结果
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionSyncResult {
    pub imported: u32,
    pub skipped: u32,
    pub files_scanned: u32,
    pub errors: Vec<String>,
}

/// 数据来源分布
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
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
    /// 其中 1 小时缓存写入（USE-11）
    cache_creation_1h_tokens: u32,
    stop_reason: Option<String>,
    timestamp: Option<String>,
    session_id: Option<String>,
}

/// 同步 Claude Code 会话日志到使用统计数据库
pub fn sync_claude_session_logs(db: &Database) -> Result<SessionSyncResult, AppError> {
    // 记录每个来源的最近同步结果与错误，供数据质量面板展示（USE-F6）
    let result = sync_claude_session_logs_inner(db);
    crate::services::usage_stats::insights::sync_status::record("claude", &result);
    result
}

fn sync_claude_session_logs_inner(db: &Database) -> Result<SessionSyncResult, AppError> {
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

    // 按会话 ID 把工作目录归因到会话行与同会话的代理行（USE-F2）
    crate::services::usage_stats::insights::projects::attribute_claude_projects(
        db,
        &projects_dir,
        &jsonl_files,
    );

    if let Err(e) = prune_missing_sync_rows(db) {
        log::warn!("[SESSION-SYNC] 清理失效同步记录失败: {e}");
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

/// 删除指向已不存在文件的 `session_log_sync` 行（USE-06）。
///
/// 只处理绝对路径；`sqlite:` 等非文件键不动。文件若之后又出现会从头重读，
/// 会话行按 request_id `INSERT OR IGNORE`，不会重复计数。
pub(crate) fn prune_missing_sync_rows(db: &Database) -> Result<usize, AppError> {
    let conn = lock_conn!(db.conn);
    let paths: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT file_path FROM session_log_sync")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.filter_map(Result::ok).collect()
    };
    let mut removed = 0;
    for path in paths {
        let p = std::path::Path::new(&path);
        if p.is_absolute() && !p.exists() {
            removed += conn
                .execute("DELETE FROM session_log_sync WHERE file_path = ?1", [&path])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
    }
    if removed > 0 {
        log::debug!("[SESSION-SYNC] 清理 {removed} 条已删除文件的同步记录");
    }
    Ok(removed)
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

    // 从上次的字节偏移直接 seek（USE-06），不再逐行读过已处理的内容
    let file_len = metadata.len() as i64;
    let stored_bytes = get_byte_offset(db, &file_path_str)?;
    let mut file =
        fs::File::open(file_path).map_err(|e| AppError::Config(format!("无法打开文件: {e}")))?;
    // (起始行号, 起始字节, 需要按行跳过的行数)
    let (start_line, start_byte, skip_lines) = match stored_bytes {
        Some(b) if b > 0 && b <= file_len => (last_offset, b, 0),
        // 文件比记录的偏移还短：被截断或重写，从头重扫（INSERT OR IGNORE 去重）
        Some(b) if b > file_len => (0, 0, 0),
        // 旧版本只记录了行偏移：按行跳过一次，之后改用字节偏移
        _ => (0, 0, last_offset),
    };
    if start_byte > 0 {
        file.seek(SeekFrom::Start(start_byte as u64))
            .map_err(|e| AppError::Config(format!("无法定位文件: {e}")))?;
    }
    let mut reader = BufReader::new(file);

    let mut line_offset: i64 = start_line;
    let mut byte_pos: i64 = start_byte;
    // 只提交以换行符结尾的完整行：正在写入的最后一行下次重读（USE-02）
    let mut committed_lines = start_line;
    let mut committed_bytes = start_byte;
    let mut messages: HashMap<String, ParsedAssistantUsage> = HashMap::new();
    let mut current_session_id: Option<String> = None;
    let mut raw_line = Vec::new();

    loop {
        raw_line.clear();
        let n = match reader.read_until(b'\n', &mut raw_line) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break, // 容忍读取错误：已提交的偏移不前移
        };
        line_offset += 1;
        byte_pos += n as i64;
        if raw_line.last() == Some(&b'\n') {
            committed_lines = line_offset;
            committed_bytes = byte_pos;
        }

        // 跳过已处理的行（仅旧的行偏移状态）
        if line_offset <= skip_lines {
            continue;
        }

        let line = String::from_utf8_lossy(&raw_line);
        let line = line.trim_end_matches(['\n', '\r']);

        if line.trim().is_empty() {
            continue;
        }

        let value: serde_json::Value = match serde_json::from_str(line) {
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
            cache_creation_1h_tokens: usage
                .pointer("/cache_creation/ephemeral_1h_input_tokens")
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

    // 写入数据库
    let mut imported: u32 = 0;
    let mut skipped: u32 = 0;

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

        match insert_session_log_entry(db, &request_id, msg) {
            Ok(true) => imported += 1,
            Ok(false) => skipped += 1,
            Err(e) => {
                log::warn!("[SESSION-SYNC] 插入失败 ({}): {e}", msg.message_id);
                skipped += 1;
            }
        }
    }

    // 更新同步状态（行偏移保留给旧版本与其他解析器，字节偏移供下次 seek）
    update_sync_state(db, &file_path_str, file_modified, committed_lines)?;
    update_byte_offset(db, &file_path_str, committed_bytes)?;

    Ok((imported, skipped))
}

/// Claude 会话文件上次处理到的字节偏移（USE-06）；未记录时为 `None`。
fn get_byte_offset(db: &Database, file_path: &str) -> Result<Option<i64>, AppError> {
    let conn = lock_conn!(db.conn);
    let result = conn.query_row(
        "SELECT last_byte_offset FROM session_log_sync WHERE file_path = ?1",
        rusqlite::params![file_path],
        |row| row.get::<_, Option<i64>>(0),
    );
    Ok(result.unwrap_or(None))
}

fn update_byte_offset(db: &Database, file_path: &str, offset: i64) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    conn.execute(
        "UPDATE session_log_sync SET last_byte_offset = ?2 WHERE file_path = ?1",
        rusqlite::params![file_path, offset],
    )
    .map_err(|e| AppError::Database(format!("更新同步状态失败: {e}")))?;
    Ok(())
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

/// 计算可安全持久化的行偏移：若文件最后一个字节不是换行符，说明最后一行可能仍在写入，
/// 不计入已处理行数，下次同步会重新解析该行。
pub(crate) fn committed_line_offset(file_path: &std::path::Path, line_count: i64) -> i64 {
    use std::io::{Read, Seek, SeekFrom};
    if line_count <= 0 {
        return line_count;
    }
    let ends_with_newline = fs::File::open(file_path)
        .and_then(|mut f| {
            let len = f.metadata()?.len();
            if len == 0 {
                return Ok(true);
            }
            f.seek(SeekFrom::Start(len - 1))?;
            let mut b = [0u8; 1];
            f.read_exact(&mut b)?;
            Ok(b[0] == b'\n')
        })
        .unwrap_or(true);
    if ends_with_newline {
        line_count
    } else {
        line_count - 1
    }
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
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT OR REPLACE INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![file_path, last_modified, last_offset, now],
    )
    .map_err(|e| AppError::Database(format!("更新同步状态失败: {e}")))?;
    Ok(())
}

/// 插入单条会话日志到 proxy_request_logs，返回是否成功插入 (true=新插入, false=已存在)
fn insert_session_log_entry(
    db: &Database,
    request_id: &str,
    msg: &ParsedAssistantUsage,
) -> Result<bool, AppError> {
    let conn = lock_conn!(db.conn);

    let created_at = msg
        .timestamp
        .as_ref()
        .and_then(|ts| {
            chrono::DateTime::parse_from_rfc3339(ts)
                .ok()
                .map(|dt| dt.timestamp())
        })
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        });

    let dedup_key = DedupKey {
        app_type: "claude",
        model: &msg.model,
        input_tokens: msg.input_tokens,
        output_tokens: msg.output_tokens,
        cache_read_tokens: msg.cache_read_tokens,
        cache_creation_tokens: msg.cache_creation_tokens,
        created_at,
    };
    // 计算费用
    let usage = TokenUsage {
        input_tokens: msg.input_tokens,
        output_tokens: msg.output_tokens,
        cache_read_tokens: msg.cache_read_tokens,
        cache_creation_tokens: msg.cache_creation_tokens,
        cache_creation_1h_tokens: msg.cache_creation_1h_tokens,
        model: Some(msg.model.clone()),
        message_id: None,
    };

    let pricing = find_model_pricing_for_session(&conn, &msg.model);
    // 会话日志不知道当时用的是哪个供应商：近似采用该应用的默认倍率（USE-19）
    let multiplier = default_cost_multiplier_on_conn(&conn, "claude");
    let multiplier_str = multiplier.to_string();
    let (input_cost, output_cost, cache_read_cost, cache_creation_cost, total_cost) = match pricing
    {
        Some(p) => {
            let cost = CostCalculator::calculate(&usage, &p, multiplier);
            (
                cost.input_cost.to_string(),
                cost.output_cost.to_string(),
                cost.cache_read_cost.to_string(),
                cost.cache_creation_cost.to_string(),
                cost.total_cost.to_string(),
            )
        }
        None => (
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
        ),
    };

    // 同一 message 的多行快照可能落在不同的同步批次：前一批只看到了 message_start
    // （output 很小），本批看到了最终块。已存在的会话行若 output 更小，用最终值更新（USE-01）。
    let existing_output: Option<u64> = conn
        .query_row(
            "SELECT output_tokens FROM proxy_request_logs
             WHERE request_id = ?1 AND data_source = 'session_log'",
            rusqlite::params![request_id],
            |row| row.get::<_, i64>(0),
        )
        .ok()
        .map(|v| v.max(0) as u64);
    if let Some(existing_output) = existing_output {
        if (msg.output_tokens as u64) > existing_output {
            conn.execute(
                "UPDATE proxy_request_logs SET
                    input_tokens = ?2, output_tokens = ?3,
                    cache_read_tokens = ?4, cache_creation_tokens = ?5,
                    input_cost_usd = ?6, output_cost_usd = ?7,
                    cache_read_cost_usd = ?8, cache_creation_cost_usd = ?9,
                    total_cost_usd = ?10, cache_creation_1h_tokens = ?11
                 WHERE request_id = ?1 AND data_source = 'session_log'",
                rusqlite::params![
                    request_id,
                    msg.input_tokens,
                    msg.output_tokens,
                    msg.cache_read_tokens,
                    msg.cache_creation_tokens,
                    input_cost,
                    output_cost,
                    cache_read_cost,
                    cache_creation_cost,
                    total_cost,
                    msg.cache_creation_1h_tokens,
                ],
            )
            .map_err(|e| AppError::Database(format!("更新会话日志失败: {e}")))?;
            // 升级为最终 token 后可能与已有代理日志匹配（USE-07）
            if let Err(e) = crate::services::usage_stats::refresh_dedup_window(&conn, created_at) {
                log::warn!("标记重复会话用量失败: {e}");
            }
        }
        return Ok(false);
    }

    if should_skip_session_insert(&conn, request_id, &dedup_key)? {
        return Ok(false);
    }

    let inserted_rows = conn
        .execute(
            "INSERT OR IGNORE INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
            latency_ms, first_token_ms, status_code, error_message, session_id,
            provider_type, is_streaming, cost_multiplier, created_at, data_source,
            cache_creation_1h_tokens
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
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
                input_cost,
                output_cost,
                cache_read_cost,
                cache_creation_cost,
                total_cost,
                0i64,               // latency_ms: 会话日志无此数据
                Option::<i64>::None, // first_token_ms
                200i64,             // status_code: 会话日志中的请求只要产生计费 token 即视为成功
                Option::<String>::None, // error_message
                msg.session_id,
                Some("session_log"), // provider_type
                1i64,               // is_streaming: Claude Code 通常使用流式
                multiplier_str,     // cost_multiplier（应用默认倍率，近似值）
                created_at,
                "session_log",      // data_source
                msg.cache_creation_1h_tokens,
            ],
        )
        .map_err(|e| AppError::Database(format!("插入会话日志失败: {e}")))?;

    // 仅在确实写入新行时通知前端，避免 INSERT OR IGNORE 跳过时产生空刷新
    if inserted_rows > 0 {
        crate::usage_events::notify_log_recorded();
    }

    Ok(true)
}

/// 应用在代理设置中的默认成本倍率（USE-19）；读取失败或无效时为 1。
///
/// 会话日志行没有供应商归属，无法使用供应商级倍率，这是一个近似值：
/// 与"按应用默认倍率计价"的代理行口径一致，但不反映当时切换到的具体供应商。
pub(crate) fn default_cost_multiplier_on_conn(
    conn: &rusqlite::Connection,
    app_type: &str,
) -> Decimal {
    use std::str::FromStr;
    conn.query_row(
        "SELECT default_cost_multiplier FROM proxy_config WHERE app_type = ?1",
        [app_type],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|raw| Decimal::from_str(raw.trim()).ok())
    .filter(|d| *d > Decimal::ZERO)
    .unwrap_or(Decimal::ONE)
}

/// 从 model_pricing 表查找模型定价（支持模糊匹配）
fn find_model_pricing_for_session(
    conn: &rusqlite::Connection,
    model_id: &str,
) -> Option<ModelPricing> {
    find_model_pricing(conn, model_id)
}

/// 查询数据来源分布统计
pub fn get_data_source_breakdown(db: &Database) -> Result<Vec<DataSourceSummary>, AppError> {
    let conn = lock_conn!(db.conn);

    let effective_filter = effective_usage_log_filter("l");
    let sql = format!(
        "SELECT COALESCE(l.data_source, 'proxy') as ds, COUNT(*) as cnt,
                (COALESCE(SUM(l.total_cost_nanos), 0) / 1000000000.0) as cost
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

    #[test]
    fn sync_rows_for_deleted_files_are_pruned() {
        let db = crate::database::Database::memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let alive = dir.path().join("alive.jsonl");
        std::fs::write(&alive, "{}\n").unwrap();
        let gone = dir.path().join("gone.jsonl");
        {
            let conn = db.conn.lock().unwrap();
            for key in [
                alive.to_string_lossy().to_string(),
                gone.to_string_lossy().to_string(),
                "sqlite:/x/opencode.db#session".to_string(),
            ] {
                conn.execute(
                    "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at) VALUES (?1, 1, 1, 1)",
                    [key],
                )
                .unwrap();
            }
        }
        assert_eq!(super::prune_missing_sync_rows(&db).unwrap(), 1);
        let conn = db.conn.lock().unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM session_log_sync", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 2);
    }

    #[test]
    fn session_rows_use_the_app_default_multiplier() {
        let db = crate::database::Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(
            super::default_cost_multiplier_on_conn(&conn, "claude"),
            rust_decimal::Decimal::ONE
        );
        conn.execute(
            "UPDATE proxy_config SET default_cost_multiplier = '1.5' WHERE app_type = 'claude'",
            [],
        )
        .unwrap();
        assert_eq!(
            super::default_cost_multiplier_on_conn(&conn, "claude").to_string(),
            "1.5"
        );
        conn.execute(
            "UPDATE proxy_config SET default_cost_multiplier = 'bogus' WHERE app_type = 'claude'",
            [],
        )
        .unwrap();
        assert_eq!(
            super::default_cost_multiplier_on_conn(&conn, "claude"),
            rust_decimal::Decimal::ONE
        );
    }

    use super::*;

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
            cache_creation_1h_tokens: 0,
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
            cache_creation_1h_tokens: 0,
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
            cache_creation_1h_tokens: 0,
            stop_reason: Some("end_turn".to_string()),
            timestamp: Some("1970-01-01T00:16:45Z".to_string()),
            session_id: Some("session-1".to_string()),
        };

        let inserted = insert_session_log_entry(&db, "session:msg_1", &msg)?;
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
    fn test_split_message_snapshot_is_upgraded_to_final_tokens() -> Result<(), AppError> {
        let db = Database::memory()?;
        let dir = tempfile::tempdir().expect("tempdir");
        let file_path = dir.path().join("split.jsonl");
        let line = |output: u64, stop: &str| {
            format!(
                r#"{{"type":"assistant","sessionId":"s1","timestamp":"2026-01-15T10:00:00.000Z","message":{{"id":"msg_split","model":"claude-sonnet-4-5-20250929","stop_reason":{stop},"usage":{{"input_tokens":100,"output_tokens":{output},"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}}}}"#
            )
        };
        // 第一批只看到 message_start 快照
        fs::write(&file_path, format!("{}\n", line(1, "null"))).expect("write");
        sync_single_file(&db, &file_path)?;
        // 第二批看到最终块
        fs::write(
            &file_path,
            format!("{}\n{}\n", line(1, "null"), line(500, "\"end_turn\"")),
        )
        .expect("write");
        // 强制视为已修改
        {
            let conn = lock_conn!(db.conn);
            conn.execute("UPDATE session_log_sync SET last_modified = 0", [])?;
        }
        sync_single_file(&db, &file_path)?;

        let conn = lock_conn!(db.conn);
        let (count, output): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), MAX(output_tokens) FROM proxy_request_logs WHERE request_id = 'session:msg_split'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(count, 1);
        assert_eq!(output, 500);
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
}

#[cfg(test)]
mod committed_offset_tests {
    use super::committed_line_offset;

    #[test]
    fn partial_last_line_is_not_committed() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.jsonl");
        std::fs::write(&p, "{\"a\":1}\n{\"b\":2}\n{\"c\":").unwrap();
        assert_eq!(committed_line_offset(&p, 3), 2);
        std::fs::write(&p, "{\"a\":1}\n{\"b\":2}\n").unwrap();
        assert_eq!(committed_line_offset(&p, 2), 2);
    }
}

#[cfg(test)]
mod byte_offset_tests {
    use super::*;

    fn line(id: &str, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","sessionId":"s1","timestamp":"2026-01-15T10:00:00.000Z","message":{{"id":"{id}","model":"claude-sonnet-4-5-20250929","stop_reason":"end_turn","usage":{{"input_tokens":10,"output_tokens":{output},"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}}}}"#
        )
    }

    fn state(db: &Database, path: &Path) -> (i64, Option<i64>) {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT last_line_offset, last_byte_offset FROM session_log_sync WHERE file_path = ?1",
            [path.to_string_lossy()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }

    fn force_modified(db: &Database) {
        let conn = db.conn.lock().unwrap();
        conn.execute("UPDATE session_log_sync SET last_modified = 0", [])
            .unwrap();
    }

    fn count(db: &Database) -> i64 {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id LIKE 'session:%'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn appends_are_read_from_the_stored_byte_offset() -> Result<(), AppError> {
        let db = Database::memory()?;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let first = format!("{}\n", line("m1", 5));
        fs::write(&path, &first).unwrap();
        assert_eq!(sync_single_file(&db, &path)?.0, 1);
        assert_eq!(state(&db, &path), (1, Some(first.len() as i64)));

        // Append one complete line and one still being written.
        let second = format!("{}\n", line("m2", 6));
        let partial = &line("m3", 7)[..40];
        fs::write(&path, format!("{first}{second}{partial}")).unwrap();
        force_modified(&db);
        assert_eq!(sync_single_file(&db, &path)?.0, 1, "only m2 is new");
        assert_eq!(
            state(&db, &path),
            (2, Some((first.len() + second.len()) as i64)),
            "the partial line is not committed"
        );

        // The writer finishes the line: it is picked up from the committed offset.
        fs::write(&path, format!("{first}{second}{}\n", line("m3", 7))).unwrap();
        force_modified(&db);
        assert_eq!(sync_single_file(&db, &path)?.0, 1);
        assert_eq!(count(&db), 3);
        Ok(())
    }

    #[test]
    fn a_truncated_file_is_rescanned_without_duplicates() -> Result<(), AppError> {
        let db = Database::memory()?;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        fs::write(&path, format!("{}\n{}\n", line("m1", 5), line("m2", 6))).unwrap();
        sync_single_file(&db, &path)?;

        // Rewritten shorter, with one new message.
        fs::write(&path, format!("{}\n", line("m9", 1))).unwrap();
        force_modified(&db);
        assert_eq!(sync_single_file(&db, &path)?.0, 1);
        assert_eq!(count(&db), 3);
        assert_eq!(state(&db, &path).0, 1);
        Ok(())
    }

    #[test]
    fn legacy_line_offset_state_is_honoured_once_then_upgraded() -> Result<(), AppError> {
        let db = Database::memory()?;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("l.jsonl");
        let content = format!("{}\n{}\n", line("old", 5), line("new", 6));
        fs::write(&path, &content).unwrap();
        // State written by an older version: one line processed, no byte offset.
        update_sync_state(&db, &path.to_string_lossy(), 0, 1)?;

        assert_eq!(sync_single_file(&db, &path)?.0, 1, "only the unseen line");
        {
            let conn = lock_conn!(db.conn);
            let old: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'session:old')",
                [],
                |r| r.get(0),
            )?;
            assert!(!old, "lines covered by the legacy offset are skipped");
        }
        assert_eq!(state(&db, &path), (2, Some(content.len() as i64)));
        Ok(())
    }
}

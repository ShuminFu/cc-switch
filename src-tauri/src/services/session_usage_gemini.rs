//! Gemini CLI 会话日志使用追踪
//!
//! 从 ~/.gemini/tmp/<project_hash>/chats/session-*.json 中提取精确 token 使用数据。
//!
//! ## 数据流
//! ```text
//! ~/.gemini/tmp/*/chats/session-*.json → 全量解析 → 费用计算 → proxy_request_logs 表
//! ```
//!
//! ## 与 Claude/Codex 解析器的差异
//! - JSON 格式（非 JSONL）：每个文件是单个 JSON 对象，包含 messages 数组
//! - 无需 delta 计算：tokens 字段是 per-message 独立值
//! - 无需状态恢复：不依赖前一条消息的累计值
//! - 天然去重：每条消息有唯一 id 字段

use crate::database::Database;
use crate::error::AppError;
use crate::gemini_config::get_gemini_dir;
use crate::proxy::usage::calculator::{CostCalculator, ModelPricing};
use crate::proxy::usage::parser::TokenUsage;
use crate::services::session_usage::{
    get_sync_state, log_rolled_up_skips, metadata_modified_nanos, session_created_at,
    write_rows_in_chunks, SessionSyncResult, SESSION_WRITE_CHUNK_ROWS,
};
use crate::services::usage_stats::{
    find_existing_row, find_matching_proxy_usage_logs, find_model_pricing, gemini_proxy_session_id,
    has_matching_proxy_usage_log, is_claimed_gemini_proxy_session, session_day_already_rolled_up,
    session_snapshot_supersedes, update_session_snapshot, DedupKey, MatchingProxyLog, SessionCosts,
};
use rusqlite::Connection;
use rust_decimal::Decimal;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const GEMINI_SESSION_DATA_SOURCE: &str = "gemini_session";

/// 从 Gemini message 中提取的 token 数据
#[derive(Debug)]
struct GeminiTokens {
    input: u32,
    output: u32,
    cached: u32,
    thoughts: u32,
}

/// 同步一个会话文件期间跨消息累计的状态。
#[derive(Debug, Default)]
struct GeminiSyncPass {
    /// 所属本地日已被汇总而未导入的新消息数
    rolled_up_skipped: u32,
    /// 本次同步已认领的 proxy 行 `request_id`：同一会话里 token 相同的两条消息
    /// 各认领一行，而不是落到同一行上
    claimed_proxy_rows: HashSet<String>,
    /// 本次同步改写了会话归属的 proxy 行数；改写随所在块的事务提交，提交后再通知界面刷新
    reassigned_proxy_rows: u32,
}

/// 待写入 proxy_request_logs 的一条 Gemini 消息
#[derive(Debug)]
struct GeminiUsageRow<'a> {
    request_id: String,
    tokens: GeminiTokens,
    model: &'a str,
    timestamp: Option<&'a str>,
}

/// 同步 Gemini 使用数据（从 JSON 会话日志）
pub fn sync_gemini_usage(db: &Database) -> Result<SessionSyncResult, AppError> {
    let gemini_dir = get_gemini_dir();

    let files = collect_gemini_session_files(&gemini_dir);

    let mut result = SessionSyncResult {
        imported: 0,
        skipped: 0,
        files_scanned: files.len() as u32,
        errors: vec![],
    };

    if files.is_empty() {
        return Ok(result);
    }

    for file_path in &files {
        match sync_single_gemini_file(db, file_path) {
            Ok((imported, skipped)) => {
                result.imported += imported;
                result.skipped += skipped;
            }
            Err(e) => {
                let msg = format!("Gemini 会话文件解析失败 {}: {e}", file_path.display());
                log::warn!("[GEMINI-SYNC] {msg}");
                result.errors.push(msg);
            }
        }
    }

    if result.imported > 0 {
        log::info!(
            "[GEMINI-SYNC] 同步完成: 导入 {} 条, 跳过 {} 条, 扫描 {} 个文件",
            result.imported,
            result.skipped,
            result.files_scanned
        );
    }

    Ok(result)
}

/// 收集所有 Gemini 会话 JSON 文件
fn collect_gemini_session_files(gemini_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();

    let tmp_dir = gemini_dir.join("tmp");
    if !tmp_dir.is_dir() {
        return files;
    }

    // 遍历 tmp/<project_hash>/chats/session-*.json
    let project_dirs = match fs::read_dir(&tmp_dir) {
        Ok(entries) => entries,
        Err(_) => return files,
    };

    for entry in project_dirs.flatten() {
        let chats_dir = entry.path().join("chats");
        if !chats_dir.is_dir() {
            continue;
        }

        let chat_files = match fs::read_dir(&chats_dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };

        for file_entry in chat_files.flatten() {
            let path = file_entry.path();
            let is_session = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("session-") && n.ends_with(".json"))
                .unwrap_or(false);
            if is_session {
                files.push(path);
            }
        }
    }

    files
}

/// 同步单个 Gemini 会话 JSON 文件，返回 (imported, skipped)
fn sync_single_gemini_file(db: &Database, file_path: &Path) -> Result<(u32, u32), AppError> {
    let file_path_str = file_path.to_string_lossy().to_string();

    // 获取文件元数据
    let metadata = fs::metadata(file_path)
        .map_err(|e| AppError::Config(format!("无法读取文件元数据: {e}")))?;
    let file_modified = metadata_modified_nanos(&metadata);

    // 检查同步状态
    let (last_modified, _last_offset) = get_sync_state(db, &file_path_str)?;

    // 文件未变化则跳过
    if file_modified <= last_modified {
        return Ok((0, 0));
    }

    // 读取并解析整个 JSON 文件
    let content = fs::read_to_string(file_path)
        .map_err(|e| AppError::Config(format!("无法读取文件: {e}")))?;
    let value: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| AppError::Config(format!("JSON 解析失败: {e}")))?;

    // 提取顶层 sessionId
    let session_id = value
        .get("sessionId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // 遍历 messages 数组
    let messages = match value.get("messages").and_then(|v| v.as_array()) {
        Some(msgs) => msgs,
        None => return Ok((0, 0)),
    };

    let mut rows: Vec<GeminiUsageRow> = Vec::new();
    let mut gemini_msg_count: i64 = 0;

    for msg in messages {
        // 只处理 type == "gemini" 的消息
        if msg.get("type").and_then(|t| t.as_str()) != Some("gemini") {
            continue;
        }

        // 提取 tokens 对象
        let tokens_obj = match msg.get("tokens") {
            Some(t) if t.is_object() => t,
            _ => continue,
        };

        let tokens = parse_gemini_tokens(tokens_obj);
        if tokens.input == 0 && tokens.output == 0 && tokens.thoughts == 0 && tokens.cached == 0 {
            continue; // 跳过全零的空 token 消息
        }

        gemini_msg_count += 1;

        // 提取消息 ID 和模型
        let message_id = msg.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
        let model = msg
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let timestamp = msg.get("timestamp").and_then(|v| v.as_str());

        // 生成唯一 request_id
        let session_id_str = session_id.as_deref().unwrap_or("unknown");
        rows.push(GeminiUsageRow {
            request_id: format!("gemini_session:{session_id_str}:{message_id}"),
            tokens,
            model,
            timestamp,
        });
    }

    // 同步游标随最后一块一起提交：写入失败时游标不前进，下一轮同步重读本文件
    // （按 request_id 去重并比较快照，重读是幂等的）
    let mut pass = GeminiSyncPass::default();
    let counts = write_rows_in_chunks(
        db,
        &rows,
        SESSION_WRITE_CHUNK_ROWS,
        Some((&file_path_str, file_modified, gemini_msg_count)),
        |conn, row| {
            insert_gemini_session_entry(
                conn,
                &row.request_id,
                &row.tokens,
                row.model,
                session_id.as_deref(),
                row.timestamp,
                &mut pass,
            )
        },
    );
    log_rolled_up_skips("GEMINI-SYNC", &file_path_str, pass.rolled_up_skipped);
    // 认领只改写已有 proxy 行、不计入导入数，write_rows_in_chunks 不会因它通知界面；
    // 通知放在事务提交之后（失败块的改写已回滚，多刷新一次无害）
    if pass.reassigned_proxy_rows > 0 {
        crate::usage_events::notify_log_recorded();
    }
    counts
}

/// 从 tokens JSON 对象中提取 token 数据
fn parse_gemini_tokens(tokens: &serde_json::Value) -> GeminiTokens {
    GeminiTokens {
        input: tokens.get("input").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        output: tokens.get("output").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        cached: tokens.get("cached").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        thoughts: tokens.get("thoughts").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
    }
}

/// 在调用方的事务内插入单条 Gemini 会话记录到 proxy_request_logs，或用更新后的快照
/// 覆盖已导入的同一消息。
///
/// 返回 true 表示确实新插入或更新了一行；所属本地日已被汇总的新消息不再导入，并累加
/// `pass.rolled_up_skipped`。与 proxy 行重复的新消息不导入，那行 proxy 由本会话认领
/// （见 [`claim_matching_proxy_row`]）。
fn insert_gemini_session_entry(
    conn: &Connection,
    request_id: &str,
    tokens: &GeminiTokens,
    model: &str,
    session_id: Option<&str>,
    timestamp: Option<&str>,
    pass: &mut GeminiSyncPass,
) -> Result<bool, AppError> {
    let created_at = session_created_at(timestamp);

    // 合并 thoughts 到 output（思考 token 按输出计费）
    let output_tokens = tokens.output + tokens.thoughts;

    let dedup_key = DedupKey {
        app_type: "gemini",
        model,
        input_tokens: tokens.input,
        output_tokens,
        cache_read_tokens: tokens.cached,
        cache_creation_tokens: 0,
        created_at,
    };
    // Gemini 每次全量重读会话文件，已导入的消息可能携带更新后的 token：
    // 仅当新快照应覆盖本来源的旧行时原地更新，proxy 行与未变化的行保持不动。
    let existing = find_existing_row(conn, request_id)?;
    if let Some(row) = &existing {
        if !session_snapshot_supersedes(row, &dedup_key, GEMINI_SESSION_DATA_SOURCE) {
            return Ok(false);
        }
    } else if session_day_already_rolled_up(conn, dedup_key.app_type, created_at)? {
        pass.rolled_up_skipped += 1;
        return Ok(false);
    } else if let Some(session_id) = session_id {
        let matches = find_matching_proxy_usage_logs(conn, &dedup_key)?;
        if !matches.is_empty() {
            claim_matching_proxy_row(conn, &matches, session_id, pass)?;
            return Ok(false);
        }
    } else if has_matching_proxy_usage_log(conn, &dedup_key)? {
        return Ok(false);
    }

    // 计算费用
    let usage = TokenUsage {
        input_tokens: tokens.input,
        output_tokens,
        cache_read_tokens: tokens.cached,
        cache_creation_tokens: 0,
        model: Some(model.to_string()),
        message_id: None,
    };

    let costs = SessionCosts::from_breakdown(
        find_gemini_pricing(conn, model)
            .map(|p| CostCalculator::calculate_for_app("gemini", &usage, &p, Decimal::from(1))),
    );

    if existing.is_some() {
        return update_session_snapshot(
            conn,
            request_id,
            GEMINI_SESSION_DATA_SOURCE,
            &dedup_key,
            &costs,
        );
    }

    conn.execute(
        "INSERT OR IGNORE INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
            latency_ms, first_token_ms, status_code, error_message, session_id,
            provider_type, is_streaming, cost_multiplier, created_at, data_source
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
        rusqlite::params![
            request_id,
            "_gemini_session",   // provider_id
            "gemini",            // app_type
            model,
            model,               // request_model = model
            tokens.input,
            output_tokens,
            tokens.cached,
            0i64,                // cache_creation_tokens
            costs.input,
            costs.output,
            costs.cache_read,
            costs.cache_creation,
            costs.total,
            0i64,                // latency_ms
            Option::<i64>::None, // first_token_ms
            200i64,              // status_code
            Option::<String>::None, // error_message
            session_id.map(|s| s.to_string()),
            Some("gemini_session"), // provider_type
            1i64,                // is_streaming
            "1.0",               // cost_multiplier
            created_at,
            GEMINI_SESSION_DATA_SOURCE,
        ],
    )
    .map_err(|e| AppError::Database(format!("插入 Gemini 会话日志失败: {e}")))?;

    // INSERT OR IGNORE 未写入时 changes() 为 0
    Ok(conn.changes() > 0)
}

/// 把与会话消息重复的 Gemini proxy 行归到该会话。
///
/// Gemini CLI 的代理请求不带会话 ID，proxy 行只有随机生成的会话 ID；消息作为
/// 重复项不再导入后，会话用量只能从这行 proxy 记录里读到，所以把它的会话 ID
/// 改写为 [`gemini_proxy_session_id`]。`matches` 按时间由近到远排列：先沿用本会话
/// 已认领、本次同步还没用过的行（重读文件时归属不变），再认领尚未归属的行；
/// 其他会话已认领的行不抢。没有可认领的行时只跳过这条消息，与此前一样。
fn claim_matching_proxy_row(
    conn: &Connection,
    matches: &[MatchingProxyLog],
    session_id: &str,
    pass: &mut GeminiSyncPass,
) -> Result<(), AppError> {
    let owner = gemini_proxy_session_id(session_id);
    let claimed = &pass.claimed_proxy_rows;
    let available = |row: &&MatchingProxyLog| !claimed.contains(&row.request_id);
    let Some(row) = matches
        .iter()
        .filter(available)
        .find(|row| row.session_id.as_deref() == Some(owner.as_str()))
        .or_else(|| {
            matches
                .iter()
                .filter(available)
                .find(|row| !is_claimed_gemini_proxy_session(row.session_id.as_deref()))
        })
    else {
        return Ok(());
    };

    pass.claimed_proxy_rows.insert(row.request_id.clone());
    if row.session_id.as_deref() != Some(owner.as_str()) {
        conn.execute(
            "UPDATE proxy_request_logs SET session_id = ?1
             WHERE request_id = ?2 AND app_type = 'gemini'",
            rusqlite::params![owner, row.request_id],
        )
        .map_err(|e| AppError::Database(format!("认领 Gemini 代理用量日志失败: {e}")))?;
        pass.reassigned_proxy_rows += 1;
    }
    Ok(())
}

/// 查找 Gemini 模型定价
fn find_gemini_pricing(conn: &Connection, model_id: &str) -> Option<ModelPricing> {
    find_model_pricing(conn, model_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::lock_conn;
    use std::time::SystemTime;

    #[test]
    fn test_collect_gemini_session_files_nonexistent() {
        let files = collect_gemini_session_files(Path::new("/nonexistent/path"));
        assert!(files.is_empty());
    }

    #[test]
    fn test_insert_gemini_session_skips_matching_proxy_log() -> Result<(), AppError> {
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
                    "gemini-proxy",
                    "google",
                    "gemini",
                    "gemini-2.5-pro",
                    "gemini-2.5-pro",
                    10,
                    7,
                    1,
                    0,
                    "0.01",
                    100,
                    200,
                    1000,
                    "proxy"
                ],
            )?;
        }

        let tokens = GeminiTokens {
            input: 10,
            output: 2,
            cached: 1,
            thoughts: 5,
        };
        let conn = lock_conn!(db.conn);
        let inserted = insert_gemini_session_entry(
            &conn,
            "gemini-session-dup",
            &tokens,
            "gemini-2.5-pro",
            Some("session-1"),
            Some("1970-01-01T00:16:45Z"),
            &mut GeminiSyncPass::default(),
        )?;
        assert!(!inserted);

        let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 1);

        Ok(())
    }

    #[test]
    fn test_resync_updates_changed_tokens() -> Result<(), AppError> {
        use std::time::Duration;

        fn write_session(path: &Path, output: u64) {
            let session = serde_json::json!({
                "sessionId": "gem-session",
                "messages": [
                    { "id": "u1", "type": "user", "content": "hi" },
                    {
                        "id": "m1",
                        "type": "gemini",
                        "model": "gemini-2.5-pro",
                        "timestamp": "2026-06-07T13:01:23Z",
                        "tokens": { "input": 1000, "output": output, "cached": 200, "thoughts": 50 }
                    }
                ]
            });
            fs::write(path, session.to_string()).unwrap();
        }

        fn bump_mtime(path: &Path, secs: u64) {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::now() + Duration::from_secs(secs))
                .unwrap();
        }

        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session-1.json");
        let request_id = "gemini_session:gem-session:m1";

        write_session(&file, 10);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 0));

        // 统计后续同步对 proxy_request_logs 发起的 UPDATE 次数
        lock_conn!(db.conn).execute_batch(
            "CREATE TEMP TABLE update_count (n INTEGER NOT NULL);
             INSERT INTO update_count VALUES (0);
             CREATE TEMP TRIGGER count_log_updates AFTER UPDATE ON proxy_request_logs
             BEGIN UPDATE update_count SET n = n + 1; END;",
        )?;
        let update_count =
            |db: &Database| -> Result<i64, AppError> {
                Ok(lock_conn!(db.conn)
                    .query_row("SELECT n FROM update_count", [], |row| row.get(0))?)
            };

        write_session(&file, 400);
        bump_mtime(&file, 10);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 0));
        assert_eq!(update_count(&db)?, 1);

        {
            let conn = lock_conn!(db.conn);
            let (count, output, total_cost): (i64, i64, String) = conn.query_row(
                "SELECT COUNT(*), MAX(output_tokens), MAX(total_cost_usd)
                 FROM proxy_request_logs WHERE request_id = ?1",
                [request_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!(count, 1);
            assert_eq!(output, 450);

            let usage = TokenUsage {
                input_tokens: 1000,
                output_tokens: 450,
                cache_read_tokens: 200,
                cache_creation_tokens: 0,
                model: Some("gemini-2.5-pro".to_string()),
                message_id: None,
            };
            let pricing = find_gemini_pricing(&conn, "gemini-2.5-pro").expect("seeded pricing");
            let expected =
                CostCalculator::calculate_for_app("gemini", &usage, &pricing, Decimal::from(1));
            assert_eq!(total_cost, expected.total_cost.to_string());
        }

        // 内容未变、仅 mtime 变化：重读后既不 UPDATE 也不计为导入
        bump_mtime(&file, 20);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 1));
        assert_eq!(update_count(&db)?, 1);

        Ok(())
    }

    /// 写入会话文件：每条消息为 (id, 距今天数, output)，input/cached 固定为 1000/200。
    /// 同时把 mtime 推后，模拟 Gemini CLI 整体重写会话文件。
    fn write_rollup_session(path: &Path, messages: &[(&str, i64, u64)], mtime_ahead_secs: u64) {
        use crate::services::session_usage::local_noon_days_ago;

        let messages: Vec<serde_json::Value> = messages
            .iter()
            .map(|(id, days_ago, output)| {
                serde_json::json!({
                    "id": id,
                    "type": "gemini",
                    "model": "gemini-2.5-pro",
                    "timestamp": local_noon_days_ago(*days_ago).to_rfc3339(),
                    "tokens": { "input": 1000, "output": output, "cached": 200, "thoughts": 0 }
                })
            })
            .collect();
        let session = serde_json::json!({ "sessionId": "gem-rollup", "messages": messages });
        fs::write(path, session.to_string()).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(mtime_ahead_secs))
            .unwrap();
    }

    #[test]
    fn gemini_failed_insert_keeps_cursor_and_retries() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session-fail.json");
        let file_key = file.to_string_lossy().to_string();
        let row_count = |db: &Database, message_id: &str| -> Result<i64, AppError> {
            Ok(lock_conn!(db.conn).query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = ?1",
                [format!("gemini_session:gem-rollup:{message_id}")],
                |row| row.get(0),
            )?)
        };

        write_rollup_session(&file, &[("m1", 0, 10), ("m_last", 0, 20)], 0);
        lock_conn!(db.conn).execute_batch(
            "CREATE TEMP TRIGGER boom BEFORE INSERT ON proxy_request_logs
             WHEN NEW.request_id = 'gemini_session:gem-rollup:m_last'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )?;

        let err = sync_single_gemini_file(&db, &file).expect_err("insert failure must surface");
        assert!(err.to_string().contains("boom"), "unexpected error: {err}");
        assert_eq!(get_sync_state(&db, &file_key)?, (0, 0));
        assert_eq!(row_count(&db, "m1")?, 0, "失败块里先写入的 m1 也被回滚");
        assert_eq!(row_count(&db, "m_last")?, 0);

        // 文件未再改动（mtime 不变）：游标未前进，下一轮同步仍会重读并补齐
        lock_conn!(db.conn).execute_batch("DROP TRIGGER boom;")?;
        assert_eq!(sync_single_gemini_file(&db, &file)?, (2, 0));
        assert_eq!(row_count(&db, "m1")?, 1);
        assert_eq!(row_count(&db, "m_last")?, 1);
        assert_eq!(get_sync_state(&db, &file_key)?.1, 2);

        // 游标已推进：再次同步不会重复导入
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 0));
        assert_eq!(row_count(&db, "m1")?, 1);
        assert_eq!(row_count(&db, "m_last")?, 1);

        Ok(())
    }

    #[test]
    fn gemini_resumed_session_does_not_reimport_rolled_up_messages() -> Result<(), AppError> {
        use crate::services::session_usage::full_usage_summary;

        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session-rollup.json");

        write_rollup_session(&file, &[("m_old", 40, 40), ("m_today", 0, 77)], 0);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (2, 0));
        db.rollup_and_prune(30)?;
        let before = full_usage_summary(&db)?;

        // 恢复会话后追加一条消息：整份文件被重读
        write_rollup_session(
            &file,
            &[("m_old", 40, 40), ("m_today", 0, 77), ("m_new", 0, 33)],
            10,
        );
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 2));

        let after = full_usage_summary(&db)?;
        assert_eq!(
            after["totalRequests"],
            before["totalRequests"].as_u64().unwrap() + 1
        );
        assert_eq!(
            after["totalOutputTokens"],
            before["totalOutputTokens"].as_u64().unwrap() + 33
        );

        Ok(())
    }

    #[test]
    fn gemini_proxy_duplicate_not_reimported_after_prune() -> Result<(), AppError> {
        use crate::services::session_usage::{full_usage_summary, local_noon_days_ago};

        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session-rollup.json");
        lock_conn!(db.conn).execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES ('proxy-twin', 'google', 'gemini', 'gemini-2.5-pro', 'gemini-2.5-pro',
                      1000, 50, 200, 0, '0.01', 100, 200, ?1, 'proxy')",
            [local_noon_days_ago(40).timestamp()],
        )?;

        write_rollup_session(&file, &[("m_twin", 40, 50), ("m_today", 0, 77)], 0);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 1));
        db.rollup_and_prune(30)?;
        let before = full_usage_summary(&db)?;

        write_rollup_session(
            &file,
            &[("m_twin", 40, 50), ("m_today", 0, 77), ("m_new", 0, 33)],
            10,
        );
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 2));

        let after = full_usage_summary(&db)?;
        assert_eq!(
            after["totalRequests"],
            before["totalRequests"].as_u64().unwrap() + 1
        );
        assert_eq!(
            after["totalOutputTokens"],
            before["totalOutputTokens"].as_u64().unwrap() + 33
        );
        let twin_rows: i64 = lock_conn!(db.conn).query_row(
            "SELECT COUNT(*) FROM proxy_request_logs
             WHERE request_id = 'gemini_session:gem-rollup:m_twin'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(twin_rows, 0);

        Ok(())
    }

    const PROXIED_AT: &str = "2026-06-07T13:01:23Z";

    /// 写入会话文件，每条消息为 (id, 相对 [`PROXIED_AT`] 的秒数)，token 固定为
    /// input 1000 / output 10 / cached 200 / thoughts 50；mtime 推后 `mtime_ahead_secs` 秒。
    fn write_proxied_session(
        path: &Path,
        session_id: &str,
        messages: &[(&str, i64)],
        mtime_ahead_secs: u64,
    ) {
        let messages: Vec<serde_json::Value> = messages
            .iter()
            .map(|(id, offset)| {
                let at = proxied_at() + offset;
                serde_json::json!({
                    "id": id,
                    "type": "gemini",
                    "model": "gemini-2.5-pro",
                    "timestamp": chrono::DateTime::from_timestamp(at, 0).unwrap().to_rfc3339(),
                    "tokens": { "input": 1000, "output": 10, "cached": 200, "thoughts": 50 }
                })
            })
            .collect();
        let session = serde_json::json!({ "sessionId": session_id, "messages": messages });
        fs::write(path, session.to_string()).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(mtime_ahead_secs))
            .unwrap();
    }

    fn proxied_at() -> i64 {
        session_created_at(Some(PROXIED_AT))
    }

    /// 代理记下的同一请求：会话 ID 是代理随机生成的，thoughts 已并入 output。
    fn insert_gemini_proxy_row(
        db: &Database,
        request_id: &str,
        session_id: &str,
        offset: i64,
    ) -> Result<(), AppError> {
        lock_conn!(db.conn).execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, session_id,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (?1, 'google', 'gemini', 'gemini-2.5-pro', 'gemini-2.5-pro', ?2,
                      1000, 60, 200, 0, '0.01', 100, 200, ?3, 'proxy')",
            rusqlite::params![request_id, session_id, proxied_at() + offset],
        )?;
        Ok(())
    }

    fn proxy_row_session(db: &Database, request_id: &str) -> Result<String, AppError> {
        Ok(lock_conn!(db.conn).query_row(
            "SELECT session_id FROM proxy_request_logs WHERE request_id = ?1",
            [request_id],
            |row| row.get(0),
        )?)
    }

    fn session_request_count(db: &Database, session_id: &str) -> Result<u64, AppError> {
        Ok(db
            .get_session_usage("gemini", session_id)?
            .map_or(0, |usage| usage.request_count))
    }

    #[test]
    fn proxied_gemini_message_attributes_proxy_row_to_its_session() -> Result<(), AppError> {
        use crate::services::session_usage::full_usage_summary;

        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session-1.json");
        insert_gemini_proxy_row(&db, "proxy-1", "0b6f3c1e-generated", -3)?;

        write_proxied_session(&file, "gem-session", &[("m1", 0)], 0);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 1));

        let rows: i64 = lock_conn!(db.conn).query_row(
            "SELECT COUNT(*) FROM proxy_request_logs",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(rows, 1);
        let usage = db
            .get_session_usage("gemini", "gem-session")?
            .expect("the proxied request belongs to the session");
        assert_eq!(usage.request_count, 1);
        assert_eq!(usage.output_tokens, 60);

        let summary = full_usage_summary(&db)?;
        assert_eq!(summary["totalRequests"], 1);
        assert_eq!(summary["totalOutputTokens"], 60);

        // 会话文件整份重读：已认领的行保持归属，不重复计数
        write_proxied_session(&file, "gem-session", &[("m1", 0)], 10);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 1));
        assert_eq!(session_request_count(&db, "gem-session")?, 1);
        assert_eq!(full_usage_summary(&db)?["totalRequests"], 1);

        Ok(())
    }

    #[test]
    fn gemini_sessions_with_identical_tokens_do_not_steal_claimed_rows() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file_a = temp.path().join("session-a.json");
        let file_b = temp.path().join("session-b.json");
        let file_c = temp.path().join("session-c.json");
        insert_gemini_proxy_row(&db, "proxy-a", "generated-a", 0)?;
        insert_gemini_proxy_row(&db, "proxy-b", "generated-b", 100)?;

        write_proxied_session(&file_a, "session-a", &[("m1", 1)], 0);
        assert_eq!(sync_single_gemini_file(&db, &file_a)?, (0, 1));
        // proxy-a 离 B 的消息更近，但已归 A 所有
        write_proxied_session(&file_b, "session-b", &[("m1", 2)], 0);
        assert_eq!(sync_single_gemini_file(&db, &file_b)?, (0, 1));
        write_proxied_session(&file_a, "session-a", &[("m1", 1)], 10);
        assert_eq!(sync_single_gemini_file(&db, &file_a)?, (0, 1));

        assert_eq!(proxy_row_session(&db, "proxy-a")?, "gemini_session-a");
        assert_eq!(proxy_row_session(&db, "proxy-b")?, "gemini_session-b");
        assert_eq!(session_request_count(&db, "session-a")?, 1);
        assert_eq!(session_request_count(&db, "session-b")?, 1);

        // 没有可认领的行：消息照旧作为重复项跳过，也不改写别人的行
        write_proxied_session(&file_c, "session-c", &[("m1", 3)], 0);
        assert_eq!(sync_single_gemini_file(&db, &file_c)?, (0, 1));
        assert_eq!(session_request_count(&db, "session-c")?, 0);
        assert_eq!(proxy_row_session(&db, "proxy-a")?, "gemini_session-a");

        Ok(())
    }

    #[test]
    fn identical_gemini_messages_of_one_session_claim_separate_rows() -> Result<(), AppError> {
        let db = Database::memory()?;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session-twins.json");
        insert_gemini_proxy_row(&db, "proxy-1", "generated-1", 0)?;
        insert_gemini_proxy_row(&db, "proxy-2", "generated-2", 5)?;

        let messages = [("m1", 0), ("m2", 5)];
        write_proxied_session(&file, "twins", &messages, 0);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 2));
        assert_eq!(session_request_count(&db, "twins")?, 2);

        // 重读时先沿用本会话已认领的行，不去抢后来出现的同指纹 proxy 行
        insert_gemini_proxy_row(&db, "proxy-3", "generated-3", 1)?;
        write_proxied_session(&file, "twins", &messages, 10);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 2));
        assert_eq!(session_request_count(&db, "twins")?, 2);
        assert_eq!(proxy_row_session(&db, "proxy-3")?, "generated-3");

        Ok(())
    }

    #[test]
    fn test_parse_gemini_tokens() {
        let json: serde_json::Value = serde_json::json!({
            "input": 8522,
            "output": 29,
            "cached": 3138,
            "thoughts": 405,
            "tool": 0,
            "total": 8956
        });
        let tokens = parse_gemini_tokens(&json);
        assert_eq!(tokens.input, 8522);
        assert_eq!(tokens.output, 29);
        assert_eq!(tokens.cached, 3138);
        assert_eq!(tokens.thoughts, 405);
        // output + thoughts = 29 + 405 = 434（用于计费）
        assert_eq!(tokens.output + tokens.thoughts, 434);
    }

    #[test]
    fn test_parse_gemini_tokens_missing_fields() {
        // 缺少某些字段时应返回 0
        let json: serde_json::Value = serde_json::json!({
            "input": 100,
            "output": 50
        });
        let tokens = parse_gemini_tokens(&json);
        assert_eq!(tokens.input, 100);
        assert_eq!(tokens.output, 50);
        assert_eq!(tokens.cached, 0);
        assert_eq!(tokens.thoughts, 0);
    }

    #[test]
    fn test_parse_gemini_tokens_all_zero() {
        let json: serde_json::Value = serde_json::json!({
            "input": 0,
            "output": 0,
            "cached": 0,
            "thoughts": 0,
            "tool": 0,
            "total": 0
        });
        let tokens = parse_gemini_tokens(&json);
        assert_eq!(tokens.input, 0);
        assert_eq!(tokens.output, 0);
        // 全零（包括 cached=0）会被 sync 逻辑跳过
        assert!(
            tokens.input == 0 && tokens.output == 0 && tokens.thoughts == 0 && tokens.cached == 0
        );
    }

    #[test]
    fn test_parse_gemini_tokens_cache_only_not_skipped() {
        // 纯缓存命中消息（input/output/thoughts=0 但 cached>0）不应被跳过
        let json: serde_json::Value = serde_json::json!({
            "input": 0,
            "output": 0,
            "cached": 5000,
            "thoughts": 0
        });
        let tokens = parse_gemini_tokens(&json);
        assert_eq!(tokens.cached, 5000);
        // 跳过条件：所有四个字段都为 0 才跳过
        let should_skip =
            tokens.input == 0 && tokens.output == 0 && tokens.thoughts == 0 && tokens.cached == 0;
        assert!(!should_skip, "纯缓存命中记录不应被跳过");
    }
}

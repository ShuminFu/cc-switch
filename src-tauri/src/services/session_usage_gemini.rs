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

use crate::database::session_reimport_cutoff;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::gemini_config::get_gemini_dir;
use crate::proxy::usage::calculator::{CostCalculator, ModelPricing};
use crate::proxy::usage::parser::TokenUsage;
use crate::services::session_usage::{
    get_sync_state, is_pruned_reimport, metadata_modified_nanos, update_sync_state,
    SessionSyncResult,
};
use crate::services::usage_stats::{
    decide_session_write, find_model_pricing, DedupKey, SessionWrite,
};
use chrono::Local;
use rust_decimal::Decimal;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Gemini 会话日志行的 `data_source`。
const GEMINI_SESSION_DATA_SOURCE: &str = "gemini_session";

/// 从 Gemini message 中提取的 token 数据
#[derive(Debug)]
struct GeminiTokens {
    input: u32,
    output: u32,
    cached: u32,
    thoughts: u32,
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

    // Gemini 每次 mtime 变化都全量重读文件（`gemini --resume` 续写旧会话即会触发）。
    // 已同步过的文件里早于剪枝 cutoff 的消息，其明细行已被 rollup 删除，不能再导入。
    let has_prior_sync_state = last_modified > 0;
    let reimport_cutoff = session_reimport_cutoff(Local::now())?;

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

    let mut imported: u32 = 0;
    let mut skipped: u32 = 0;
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
        let created_at = gemini_created_at(msg.get("timestamp").and_then(|v| v.as_str()));
        if is_pruned_reimport(created_at, has_prior_sync_state, reimport_cutoff) {
            skipped += 1;
            continue;
        }

        // 生成唯一 request_id
        let session_id_str = session_id.as_deref().unwrap_or("unknown");
        let request_id = format!("gemini_session:{session_id_str}:{message_id}");

        match insert_gemini_session_entry(
            db,
            &request_id,
            &tokens,
            model,
            session_id.as_deref(),
            created_at,
        ) {
            Ok(true) => imported += 1,
            Ok(false) => skipped += 1,
            Err(e) => {
                log::warn!("[GEMINI-SYNC] 插入失败 ({}): {e}", request_id);
                skipped += 1;
            }
        }
    }

    // 更新同步状态
    update_sync_state(db, &file_path_str, file_modified, gemini_msg_count)?;

    Ok((imported, skipped))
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

/// Gemini 消息时间戳（RFC3339）→ epoch 秒；缺失或无法解析时回落为当前时间。
fn gemini_created_at(timestamp: Option<&str>) -> i64 {
    timestamp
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
        })
}

/// 插入单条 Gemini 会话记录到 proxy_request_logs
fn insert_gemini_session_entry(
    db: &Database,
    request_id: &str,
    tokens: &GeminiTokens,
    model: &str,
    session_id: Option<&str>,
    created_at: i64,
) -> Result<bool, AppError> {
    let conn = lock_conn!(db.conn);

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
    // Gemini 每次 mtime 变化都会全量重读文件：已有本源行且 token 变大时走下方
    // UPSERT 的更新分支；他源行、output 变小或值未变时跳过。
    if decide_session_write(&conn, request_id, GEMINI_SESSION_DATA_SOURCE, &dedup_key)?
        == SessionWrite::Skip
    {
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

    let pricing = find_gemini_pricing(&conn, model);
    let multiplier = Decimal::from(1);
    let (input_cost, output_cost, cache_read_cost, cache_creation_cost, total_cost) = match pricing
    {
        Some(p) => {
            let cost = CostCalculator::calculate_for_app("gemini", &usage, &p, multiplier);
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

    // 使用 UPSERT：新记录插入，已存在记录更新 token 和费用（Gemini 全量重读可能携带更新值）。
    // 更新分支只改本源行，且 output 单调不减（与 decide_session_write 一致的 SQL 兜底）。
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
            latency_ms, first_token_ms, status_code, error_message, session_id,
            provider_type, is_streaming, cost_multiplier, created_at, data_source
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)
        ON CONFLICT(request_id) DO UPDATE SET
            model = excluded.model,
            input_tokens = excluded.input_tokens,
            output_tokens = excluded.output_tokens,
            cache_read_tokens = excluded.cache_read_tokens,
            input_cost_usd = excluded.input_cost_usd,
            output_cost_usd = excluded.output_cost_usd,
            cache_read_cost_usd = excluded.cache_read_cost_usd,
            cache_creation_cost_usd = excluded.cache_creation_cost_usd,
            total_cost_usd = excluded.total_cost_usd
        WHERE (input_tokens != excluded.input_tokens
               OR output_tokens != excluded.output_tokens
               OR cache_read_tokens != excluded.cache_read_tokens
               OR model != excluded.model)
          AND proxy_request_logs.data_source = excluded.data_source
          AND excluded.output_tokens >= proxy_request_logs.output_tokens",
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
            input_cost,
            output_cost,
            cache_read_cost,
            cache_creation_cost,
            total_cost,
            0i64,                // latency_ms
            Option::<i64>::None, // first_token_ms
            200i64,              // status_code
            Option::<String>::None, // error_message
            session_id.map(|s| s.to_string()),
            Some("gemini_session"), // provider_type
            1i64,                // is_streaming
            "1.0",               // cost_multiplier
            created_at,
            GEMINI_SESSION_DATA_SOURCE, // data_source
        ],
    )
    .map_err(|e| AppError::Database(format!("插入 Gemini 会话日志失败: {e}")))?;

    // changes() > 0 表示新插入或已更新，== 0 表示值完全相同（无实际变更）
    let changed = conn.changes() > 0;
    if changed {
        crate::usage_events::notify_log_recorded();
    }
    Ok(changed)
}

/// 查找 Gemini 模型定价
fn find_gemini_pricing(conn: &rusqlite::Connection, model_id: &str) -> Option<ModelPricing> {
    find_model_pricing(conn, model_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::session_usage::test_support::set_mtime_secs;
    use tempfile::tempdir;

    fn gemini_message(
        id: &str,
        timestamp: &str,
        input: u64,
        output: u64,
        thoughts: u64,
    ) -> serde_json::Value {
        serde_json::json!({
            "type": "gemini",
            "id": id,
            "model": "gemini-2.5-pro",
            "timestamp": timestamp,
            "tokens": { "input": input, "output": output, "cached": 0, "thoughts": thoughts }
        })
    }

    fn write_gemini_session(path: &Path, messages: &[serde_json::Value]) {
        let content = serde_json::json!({ "sessionId": "gemini-s1", "messages": messages });
        fs::write(path, content.to_string()).unwrap();
    }

    /// (output_tokens, total_cost_usd)
    fn gemini_row(db: &Database, request_id: &str) -> Result<(i64, String), AppError> {
        let conn = lock_conn!(db.conn);
        Ok(conn.query_row(
            "SELECT output_tokens, total_cost_usd FROM proxy_request_logs WHERE request_id = ?1",
            [request_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?)
    }

    fn rfc3339_days_ago(days: i64) -> String {
        (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339()
    }

    /// (request_count, input_tokens, output_tokens, total_cost)
    fn rollup_sums(db: &Database) -> Result<(i64, i64, i64, f64), AppError> {
        let conn = lock_conn!(db.conn);
        Ok(conn.query_row(
            "SELECT COALESCE(SUM(request_count), 0), COALESCE(SUM(input_tokens), 0),
                    COALESCE(SUM(output_tokens), 0),
                    COALESCE(SUM(CAST(total_cost_usd AS REAL)), 0)
             FROM usage_daily_rollups",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?)
    }

    fn request_exists(db: &Database, request_id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(db.conn);
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = ?1)",
            [request_id],
            |row| row.get(0),
        )?)
    }

    /// 逐列快照：Gemini 解析器首次导入固定 fixture 写入的行。
    const GEMINI_GOLDEN_ROWS: &str = concat!(
        "request_id='gemini_session:gemini-s1:m_cache'; provider_id='_gemini_session'; app_type='gemini'; model='gemini-2.5-pro'; request_model='gemini-2.5-pro'; pricing_model=NULL; input_tokens=0; output_tokens=0; cache_read_tokens=5000; cache_creation_tokens=0; input_token_semantics=0; input_cost_usd='0'; output_cost_usd='0'; cache_read_cost_usd='0.000625'; cache_creation_cost_usd='0'; total_cost_usd='0.000625'; latency_ms=0; first_token_ms=NULL; duration_ms=NULL; status_code=200; error_message=NULL; session_id='gemini-s1'; provider_type='gemini_session'; is_streaming=1; cost_multiplier='1.0'; created_at=1775390700; data_source='gemini_session'\n",
        "request_id='gemini_session:gemini-s1:m_full'; provider_id='_gemini_session'; app_type='gemini'; model='gemini-2.5-pro'; request_model='gemini-2.5-pro'; pricing_model=NULL; input_tokens=8522; output_tokens=434; cache_read_tokens=3138; cache_creation_tokens=0; input_token_semantics=0; input_cost_usd='0.00673'; output_cost_usd='0.00434'; cache_read_cost_usd='0.00039225'; cache_creation_cost_usd='0'; total_cost_usd='0.01146225'; latency_ms=0; first_token_ms=NULL; duration_ms=NULL; status_code=200; error_message=NULL; session_id='gemini-s1'; provider_type='gemini_session'; is_streaming=1; cost_multiplier='1.0'; created_at=1775390400; data_source='gemini_session'\n",
    );

    #[test]
    fn characterize_gemini_first_import_rows() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::dump_request_log_rows;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session-golden.json");
        let cache_only = serde_json::json!({
            "type": "gemini",
            "id": "m_cache",
            "model": "gemini-2.5-pro",
            "timestamp": "2026-04-05T12:05:00Z",
            "tokens": { "input": 0, "output": 0, "cached": 5000, "thoughts": 0 }
        });
        let full = serde_json::json!({
            "type": "gemini",
            "id": "m_full",
            "model": "gemini-2.5-pro",
            "timestamp": "2026-04-05T12:00:00Z",
            "tokens": { "input": 8522, "output": 29, "cached": 3138, "thoughts": 405 }
        });
        write_gemini_session(&file, &[full, cache_only]);
        set_mtime_secs(&file, 1_900_000_000);

        assert_eq!(sync_single_gemini_file(&db, &file)?, (2, 0));
        let rows = dump_request_log_rows(&db)?;
        assert_eq!(rows, GEMINI_GOLDEN_ROWS, "actual rows:\n{rows}");
        Ok(())
    }

    #[test]
    fn characterize_gemini_sync_counts_and_notifications() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::{
            make_request_log_inserts_noop, request_log_count,
        };
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session-counts.json");
        let ts = rfc3339_days_ago(1);
        write_gemini_session(
            &file,
            &[
                gemini_message("m1", &ts, 100, 10, 0),
                gemini_message("m2", &ts, 200, 20, 0),
            ],
        );
        set_mtime_secs(&file, 1_900_000_000);
        take_notify_count();

        assert_eq!(sync_single_gemini_file(&db, &file)?, (2, 0));
        assert_eq!(take_notify_count(), 2);

        // m1 token 变大 → 更新并计入 imported；m2 未变 → 跳过
        write_gemini_session(
            &file,
            &[
                gemini_message("m1", &ts, 100, 30, 0),
                gemini_message("m2", &ts, 200, 20, 0),
            ],
        );
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 1));
        assert_eq!(take_notify_count(), 1);

        // INSERT 未写入任何行时：已按 changes() 计为 skipped
        let noop_db = Database::memory()?;
        make_request_log_inserts_noop(&noop_db)?;
        set_mtime_secs(&file, 1_900_000_200);
        assert_eq!(sync_single_gemini_file(&noop_db, &file)?, (0, 2));
        assert_eq!(take_notify_count(), 0);
        assert_eq!(request_log_count(&noop_db)?, 0);
        Ok(())
    }

    #[test]
    fn test_resumed_old_session_does_not_reimport_pruned_messages() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session-resume.json");
        let old = gemini_message("m_old", &rfc3339_days_ago(40), 1000, 100, 0);
        let recent = gemini_message("m_recent", &rfc3339_days_ago(1), 2000, 200, 0);

        write_gemini_session(&file, &[old.clone(), recent.clone()]);
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (2, 0));

        // 旧消息被汇总进 rollup 并删除明细
        assert_eq!(db.rollup_and_prune(30)?, 1);
        let rollups_before = rollup_sums(&db)?;
        assert_eq!(rollups_before.0, 1);
        assert!(!request_exists(&db, "gemini_session:gemini-s1:m_old")?);

        // `gemini --resume` 续写会话：文件整体重写并追加新消息
        let new = gemini_message("m_new", &rfc3339_days_ago(0), 3000, 300, 0);
        write_gemini_session(&file, &[old, recent, new]);
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(
            sync_single_gemini_file(&db, &file)?,
            (1, 2),
            "只导入新消息；已剪枝的旧消息与未变的近期消息均跳过"
        );

        assert!(
            !request_exists(&db, "gemini_session:gemini-s1:m_old")?,
            "已剪枝的历史不得被重新导入"
        );
        assert!(request_exists(&db, "gemini_session:gemini-s1:m_new")?);
        assert_eq!(rollup_sums(&db)?, rollups_before, "旧日 rollup 不得变化");

        // 再次剪枝也不会把旧消息二次累加进 rollup
        db.rollup_and_prune(30)?;
        assert_eq!(rollup_sums(&db)?, rollups_before);
        Ok(())
    }

    #[test]
    fn test_first_import_of_old_gemini_file_imports_history() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session-old.json");
        write_gemini_session(
            &file,
            &[gemini_message("m_old", &rfc3339_days_ago(40), 1000, 100, 0)],
        );
        set_mtime_secs(&file, 1_900_000_000);

        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 0));
        assert!(request_exists(&db, "gemini_session:gemini-s1:m_old")?);
        Ok(())
    }

    #[test]
    fn test_gemini_resync_updates_changed_tokens() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("session-1.json");
        // 近期消息（早于剪枝 cutoff 的消息在已同步文件里会被 DATA-04 守卫跳过）
        let ts = rfc3339_days_ago(1);
        let ts = ts.as_str();

        write_gemini_session(&file, &[gemini_message("m1", ts, 100, 10, 0)]);
        set_mtime_secs(&file, 1_900_000_000);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 0));
        let (output, first_cost) = gemini_row(&db, "gemini_session:gemini-s1:m1")?;
        assert_eq!(output, 10);

        // 全量重读时同一消息携带了更大的 token：应原地更新并计入 imported
        write_gemini_session(&file, &[gemini_message("m1", ts, 100, 50, 5)]);
        set_mtime_secs(&file, 1_900_000_100);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (1, 0));
        let (output, updated_cost) = gemini_row(&db, "gemini_session:gemini-s1:m1")?;
        assert_eq!(output, 55, "output + thoughts 应被更新");
        assert_ne!(updated_cost, first_cost, "费用应按新 token 重算");

        // 值未变：跳过
        set_mtime_secs(&file, 1_900_000_200);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 1));

        // output 变小：不得降级
        write_gemini_session(&file, &[gemini_message("m1", ts, 100, 5, 0)]);
        set_mtime_secs(&file, 1_900_000_300);
        assert_eq!(sync_single_gemini_file(&db, &file)?, (0, 1));
        assert_eq!(gemini_row(&db, "gemini_session:gemini-s1:m1")?.0, 55);

        let conn = lock_conn!(db.conn);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 1);
        Ok(())
    }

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
        let inserted = insert_gemini_session_entry(
            &db,
            "gemini-session-dup",
            &tokens,
            "gemini-2.5-pro",
            Some("session-1"),
            gemini_created_at(Some("1970-01-01T00:16:45Z")),
        )?;
        assert!(!inserted);

        let conn = lock_conn!(db.conn);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 1);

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

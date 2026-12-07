//! OpenCode 会话日志使用追踪
//!
//! 从 ~/.local/share/opencode/opencode.db (SQLite) 中提取精确 token 使用数据。
//!
//! ## 数据流
//! ```text
//! ~/.local/share/opencode/opencode.db
//!   → session 表获取所有会话
//!   → message 表获取 assistant 消息
//!   → 解析 data JSON 提取 tokens/cost/model
//!   → proxy_request_logs 表
//! ```

use crate::database::{session_reimport_cutoff, Database};
use crate::error::AppError;
use crate::opencode_config::get_opencode_db_path;
use crate::services::session_usage::{
    get_sync_state, is_pruned_reimport, metadata_modified_nanos, update_sync_state,
    SessionSyncResult,
};
use crate::services::session_usage_store::{
    self, notify_if_imported, now_epoch_secs, write_session_rows_batched, OwnedSessionUsageRow,
    SessionUsageRow, SyncStateUpdate,
};
use chrono::Local;
use rust_decimal::Decimal;
use std::fs;
use std::path::Path;
use std::str::FromStr;

/// 会话级同步状态（`session_log_sync` 中 `{db_path}:{session_id}` 条目）的
/// `last_line_offset` 取此值、`last_modified` 为 0 时，表示该会话已同步过其已完成
/// 消息，但因仍有未完成消息而尚未推进水位。会话条目的 offset 原本恒为 0。
const SESSION_SEEN_MARKER: i64 = 1;

/// 从 opencode message.data JSON 中提取的 token 和费用数据
struct OpenCodeMessageData {
    input_tokens: u32,
    output_tokens: u32,
    reasoning_tokens: u32,
    cache_read_tokens: u32,
    cache_write_tokens: u32,
    cost: f64,
    model_id: String,
    timestamp_ms: i64,
}

struct OpenCodeMessageQueryResult {
    messages: Vec<(String, OpenCodeMessageData)>,
    has_incomplete_usage: bool,
}

/// 同步 OpenCode 使用数据
pub fn sync_opencode_usage(db: &Database) -> Result<SessionSyncResult, AppError> {
    sync_opencode_db(db, &get_opencode_db_path())
}

/// 从指定路径的 opencode.db 同步使用数据
fn sync_opencode_db(db: &Database, db_path: &Path) -> Result<SessionSyncResult, AppError> {
    if !db_path.exists() {
        return Ok(SessionSyncResult {
            imported: 0,
            skipped: 0,
            files_scanned: 0,
            errors: vec![],
        });
    }

    let db_path_str = db_path.to_string_lossy().to_string();

    // 检查文件修改时间。
    // opencode 的数据库运行在 WAL 模式：新提交先落在 -wal 文件里，
    // 主库文件只有在 checkpoint 时才更新。因此必须同时考虑 -wal 的
    // mtime，否则会在 checkpoint 之前漏掉刚写入的会话。
    let metadata = fs::metadata(db_path)
        .map_err(|e| AppError::Config(format!("无法读取 opencode.db 元数据: {e}")))?;
    let mut file_modified = metadata_modified_nanos(&metadata);

    let wal_path = db_path.with_extension("db-wal");
    if let Ok(wal_meta) = fs::metadata(&wal_path) {
        file_modified = file_modified.max(metadata_modified_nanos(&wal_meta));
    }

    let (last_modified, _last_offset) = get_sync_state(db, &db_path_str)?;

    // 文件未变化则跳过
    if file_modified <= last_modified {
        return Ok(SessionSyncResult {
            imported: 0,
            skipped: 0,
            files_scanned: 1,
            errors: vec![],
        });
    }

    // 打开 opencode 的 SQLite 数据库（只读）
    let opencode_conn =
        rusqlite::Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| AppError::Database(format!("无法打开 opencode.db: {e}")))?;

    let mut result = SessionSyncResult {
        imported: 0,
        skipped: 0,
        files_scanned: 1,
        errors: vec![],
    };
    let mut has_sync_errors = false;

    // 查询所有会话
    let sessions = query_sessions(&opencode_conn)?;
    let reimport_cutoff = session_reimport_cutoff(Local::now())?;

    for (session_id, time_updated) in &sessions {
        // 检查会话是否需要重新同步
        let sync_key = format!("{db_path_str}:{session_id}");
        let (sess_last_modified, sess_seen_marker) = get_sync_state(db, &sync_key)?;
        if *time_updated <= sess_last_modified {
            continue; // 会话未更新，跳过
        }
        // 会话水位前移时（如 `opencode -s` 续写旧会话）会重查该会话全部消息；
        // 已同步过的会话里早于剪枝 cutoff 的消息，其明细已被 rollup 删除，不能再导入。
        // 含未完成消息的会话不推进水位，改由「已见过」标记表示已同步过（见下方）。
        let has_prior_sync_state =
            sess_last_modified > 0 || sess_seen_marker >= SESSION_SEEN_MARKER;

        // 查询该会话的所有 assistant 消息
        let query_result = match query_assistant_messages(&opencode_conn, session_id) {
            Ok(query_result) => query_result,
            Err(e) => {
                let msg = format!("OpenCode 会话消息查询失败 {session_id}: {e}");
                log::warn!("[OPENCODE-SYNC] {msg}");
                result.errors.push(msg);
                has_sync_errors = true;
                continue;
            }
        };

        let queried = query_result.messages.len();
        let messages =
            filter_pruned_reimports(query_result.messages, has_prior_sync_state, reimport_cutoff);
        result.skipped += (queried - messages.len()) as u32;
        let rows: Vec<OwnedSessionUsageRow> = messages
            .iter()
            .map(|(message_id, msg_data)| opencode_session_row(session_id, message_id, msg_data))
            .collect();
        let borrowed: Vec<SessionUsageRow> =
            rows.iter().map(OwnedSessionUsageRow::as_row).collect();

        // 会话级同步状态与最后一批行同事务提交。
        let session_state = if query_result.has_incomplete_usage {
            // 未完成消息补全前不推进水位，下次仍会重查本会话。但本轮已处理了它的
            // 全部已完成消息：首次遇到时记下「已见过」标记，使之后的重查同样受
            // 剪枝守卫保护。否则一条永远停在未完成状态的消息（如 CLI 被强杀）会让
            // 该会话每次都被当作首次导入，已剪枝的旧消息被反复重新导入。
            (!has_prior_sync_state).then_some(SyncStateUpdate {
                file_path: &sync_key,
                last_modified: 0,
                last_offset: SESSION_SEEN_MARKER,
            })
        } else {
            Some(SyncStateUpdate {
                file_path: &sync_key,
                last_modified: *time_updated,
                last_offset: 0,
            })
        };

        // 单行的确定性错误只跳过该行（会话照常推进）；瞬时数据库错误时会话与
        // 文件级状态都不推进，确保下次可重试（已提交的行按 request_id 去重）。
        match write_session_rows_batched(
            db,
            &session_usage_store::OPENCODE,
            &borrowed,
            session_state,
        ) {
            Ok(stats) => {
                result.imported += stats.imported();
                result.skipped += stats.skipped;
            }
            Err(e) => {
                let msg = format!("OpenCode 会话写入失败 {session_id}: {e}");
                log::warn!("[OPENCODE-SYNC] {msg}");
                result.errors.push(msg);
                has_sync_errors = true;
            }
        }
    }

    // 本轮已提交的行先通知前端：下方文件级状态写入失败提前返回时也不漏通知。
    notify_if_imported(result.imported);

    // 仅在本轮完全成功时推进文件级状态；否则保留下次重试入口。
    if !has_sync_errors {
        update_sync_state(db, &db_path_str, file_modified, 0)?;
    }

    if result.imported > 0 {
        log::info!(
            "[OPENCODE-SYNC] 同步完成: 导入 {} 条, 跳过 {} 条, 扫描 {} 个会话",
            result.imported,
            result.skipped,
            sessions.len()
        );
    }

    Ok(result)
}

/// 去掉「已同步会话里早于剪枝 cutoff」的消息（见 [`is_pruned_reimport`]）。
///
/// 只在 `timestamp_ms > 0` 时判断；缺失时间戳的消息落库时回落为当前时间，
/// 不会落在 cutoff 之前，因此保留。
fn filter_pruned_reimports(
    messages: Vec<(String, OpenCodeMessageData)>,
    has_prior_sync_state: bool,
    cutoff: i64,
) -> Vec<(String, OpenCodeMessageData)> {
    if !has_prior_sync_state {
        return messages;
    }
    messages
        .into_iter()
        .filter(|(_, msg)| {
            msg.timestamp_ms <= 0
                || !is_pruned_reimport(msg.timestamp_ms / 1000, has_prior_sync_state, cutoff)
        })
        .collect()
}

/// 查询所有会话的 (id, sync_watermark)
fn query_sessions(conn: &rusqlite::Connection) -> Result<Vec<(String, i64)>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT s.id,
                    MAX(s.time_updated, COALESCE(MAX(m.time_updated), s.time_updated)) AS sync_watermark
             FROM session s
             LEFT JOIN message m ON m.session_id = s.id
             GROUP BY s.id
             ORDER BY sync_watermark",
        )
        .map_err(|e| AppError::Database(format!("准备会话查询失败: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|e| AppError::Database(format!("查询会话失败: {e}")))?;

    let mut sessions = Vec::new();
    for row in rows {
        sessions.push(row.map_err(|e| AppError::Database(format!("读取会话行失败: {e}")))?);
    }

    Ok(sessions)
}

/// 查询某会话的已完成 assistant 消息，并标记是否还有未完成 usage 消息。
fn query_assistant_messages(
    conn: &rusqlite::Connection,
    session_id: &str,
) -> Result<OpenCodeMessageQueryResult, AppError> {
    let mut stmt = conn
        .prepare("SELECT id, data FROM message WHERE session_id = ?1 ORDER BY time_created")
        .map_err(|e| AppError::Database(format!("准备消息查询失败: {e}")))?;

    let rows = stmt
        .query_map([session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| AppError::Database(format!("查询消息失败: {e}")))?;

    let mut messages = Vec::new();
    let mut has_incomplete_usage = false;
    for row in rows {
        let (message_id, data_json) =
            row.map_err(|e| AppError::Database(format!("读取消息行失败: {e}")))?;

        // 只处理 assistant 消息
        let value: serde_json::Value = match serde_json::from_str(&data_json) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if value.get("role").and_then(|r| r.as_str()) != Some("assistant") {
            continue;
        }

        // 必须有 tokens 字段
        if value.get("tokens").is_none() {
            continue;
        }

        // 跳过未完成的消息：进行中只有半截 token，且因 INSERT OR IGNORE 无法回填
        if value.get("time").and_then(|t| t.get("completed")).is_none() {
            has_incomplete_usage = true;
            continue;
        }

        if let Some(msg_data) = parse_message_data(&value) {
            messages.push((message_id, msg_data));
        }
    }

    Ok(OpenCodeMessageQueryResult {
        messages,
        has_incomplete_usage,
    })
}

/// 解析 opencode message.data JSON 为结构化数据
fn parse_message_data(value: &serde_json::Value) -> Option<OpenCodeMessageData> {
    let tokens = value.get("tokens")?;

    let input_tokens = tokens.get("input").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let output_tokens = tokens.get("output").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let reasoning_tokens = tokens
        .get("reasoning")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    let cache_obj = tokens.get("cache");
    let cache_read_tokens = cache_obj
        .and_then(|c| c.get("read"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let cache_write_tokens = cache_obj
        .and_then(|c| c.get("write"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    // 跳过全零 token 的消息
    if input_tokens == 0
        && output_tokens == 0
        && reasoning_tokens == 0
        && cache_read_tokens == 0
        && cache_write_tokens == 0
    {
        return None;
    }

    let cost = value.get("cost").and_then(|v| v.as_f64()).unwrap_or(0.0);

    let model_id = value
        .get("modelID")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    let timestamp_ms = value
        .get("time")
        .and_then(|t| t.get("created"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    Some(OpenCodeMessageData {
        input_tokens,
        output_tokens,
        reasoning_tokens,
        cache_read_tokens,
        cache_write_tokens,
        cost,
        model_id,
        timestamp_ms,
    })
}

/// 一条 OpenCode 已完成消息对应的会话用量行。
///
/// 只导入已完成的消息，行一经写入不可变（[`session_usage_store::OPENCODE`]）。
fn opencode_session_row(
    session_id: &str,
    message_id: &str,
    msg: &OpenCodeMessageData,
) -> OwnedSessionUsageRow {
    let created_at = if msg.timestamp_ms > 0 {
        msg.timestamp_ms / 1000
    } else {
        now_epoch_secs()
    };
    OwnedSessionUsageRow {
        request_id: format!("opencode_session:{session_id}:{message_id}"),
        model: msg.model_id.clone(),
        // OpenCode 使用 Anthropic 风格：input 是新鲜输入，cache 单独计；
        // output 包含 reasoning tokens（按输出计费）
        input: msg.input_tokens,
        output: msg.output_tokens.saturating_add(msg.reasoning_tokens),
        cache_read: msg.cache_read_tokens,
        cache_creation: msg.cache_write_tokens,
        session_id: Some(session_id.to_string()),
        created_at,
        cost_override: opencode_cost_override(msg.cost),
    }
}

/// OpenCode 已算好的费用：> 0 时直接作为总价使用（它是聚合值，无法拆分到各费用列）；
/// 为 0（如免费模型）时返回 `None`，改用 cc-switch 自带的模型定价计算。
///
/// 经 `f64` 的十进制文本转换，保证落库的 `total_cost_usd` 与 OpenCode 原值的
/// 文本表示一致。
fn opencode_cost_override(cost: f64) -> Option<Decimal> {
    if cost > 0.0 {
        Decimal::from_str(&cost.to_string()).ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::lock_conn;
    use crate::services::session_usage::test_support::set_mtime_secs;
    use tempfile::tempdir;

    fn message_at(timestamp_ms: i64) -> OpenCodeMessageData {
        OpenCodeMessageData {
            input_tokens: 10,
            output_tokens: 5,
            reasoning_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost: 0.0,
            model_id: "m".to_string(),
            timestamp_ms,
        }
    }

    #[test]
    fn test_filter_pruned_reimports_only_with_prior_state() {
        let cutoff = 1_000; // 秒
        let build = || {
            vec![
                ("old".to_string(), message_at(999_000)),
                ("at_cutoff".to_string(), message_at(1_000_000)),
                ("new".to_string(), message_at(2_000_000)),
                ("no_timestamp".to_string(), message_at(0)),
            ]
        };
        let ids = |messages: Vec<(String, OpenCodeMessageData)>| -> Vec<String> {
            messages.into_iter().map(|(id, _)| id).collect()
        };

        // 已同步过的会话：只去掉早于 cutoff 的消息，缺失时间戳的保留
        assert_eq!(
            ids(filter_pruned_reimports(build(), true, cutoff)),
            vec!["at_cutoff", "new", "no_timestamp"]
        );
        // 首次同步的会话：完整导入历史
        assert_eq!(
            ids(filter_pruned_reimports(build(), false, cutoff)),
            vec!["old", "at_cutoff", "new", "no_timestamp"]
        );
    }

    #[test]
    fn test_opencode_cost_override_keeps_decimal_text() {
        assert_eq!(
            opencode_cost_override(0.0023113).map(|d| d.to_string()),
            Some("0.0023113".to_string())
        );
        assert_eq!(
            opencode_cost_override(1.5).map(|d| d.to_string()),
            Some("1.5".to_string())
        );
        assert_eq!(opencode_cost_override(0.0), None);
        assert_eq!(opencode_cost_override(-0.5), None);
    }

    fn ms_days_ago(days: i64) -> i64 {
        (chrono::Utc::now() - chrono::Duration::days(days)).timestamp_millis()
    }

    fn create_opencode_db(path: &Path, session_id: &str) {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, time_updated INTEGER);
             CREATE TABLE message (
                 id TEXT PRIMARY KEY,
                 session_id TEXT,
                 time_created INTEGER,
                 time_updated INTEGER,
                 data TEXT
             );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session VALUES (?1, 0)",
            rusqlite::params![session_id],
        )
        .unwrap();
    }

    fn add_opencode_message(path: &Path, session_id: &str, id: &str, created_ms: i64) {
        let conn = rusqlite::Connection::open(path).unwrap();
        let data = serde_json::json!({
            "role": "assistant",
            "cost": 0.01,
            "tokens": { "input": 1000, "output": 100, "reasoning": 0,
                        "cache": { "read": 0, "write": 0 } },
            "modelID": "deepseek-v4-pro",
            "time": { "created": created_ms, "completed": created_ms + 1000 }
        })
        .to_string();
        conn.execute(
            "INSERT INTO message VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, session_id, created_ms, created_ms + 1000, data],
        )
        .unwrap();
    }

    fn request_exists(db: &Database, request_id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(db.conn);
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = ?1)",
            [request_id],
            |row| row.get(0),
        )?)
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

    fn add_opencode_message_data(path: &Path, session_id: &str, id: &str, data: serde_json::Value) {
        let created_ms = data["time"]["created"].as_i64().unwrap_or(0);
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute(
            "INSERT INTO message VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                id,
                session_id,
                created_ms,
                created_ms + 1000,
                data.to_string()
            ],
        )
        .unwrap();
    }

    /// 固定 fixture：一条自带费用（cost 覆盖）、一条免费（按内置定价计算）。
    fn add_characterization_messages(path: &Path) {
        add_opencode_message_data(
            path,
            "s1",
            "m_priced_by_opencode",
            serde_json::json!({
                "role": "assistant",
                "cost": 0.0023113,
                "tokens": { "input": 3272, "output": 383, "reasoning": 419,
                            "cache": { "read": 52480, "write": 0 } },
                "modelID": "deepseek-v4-pro",
                "time": { "created": 1775390400000i64, "completed": 1775390410000i64 }
            }),
        );
        add_opencode_message_data(
            path,
            "s1",
            "m_priced_locally",
            serde_json::json!({
                "role": "assistant",
                "cost": 0,
                "tokens": { "input": 1000, "output": 200, "reasoning": 50,
                            "cache": { "read": 300, "write": 40 } },
                "modelID": "gpt-5.4",
                "time": { "created": 1775390460000i64, "completed": 1775390470000i64 }
            }),
        );
    }

    /// 逐列快照：OpenCode 解析器首次导入固定 fixture 写入的行。
    const OPENCODE_GOLDEN_ROWS: &str = concat!(
        "request_id='opencode_session:s1:m_priced_by_opencode'; provider_id='_opencode_session'; app_type='opencode'; model='deepseek-v4-pro'; request_model='deepseek-v4-pro'; pricing_model=NULL; input_tokens=3272; output_tokens=802; cache_read_tokens=52480; cache_creation_tokens=0; input_token_semantics=0; input_cost_usd='0'; output_cost_usd='0'; cache_read_cost_usd='0'; cache_creation_cost_usd='0'; total_cost_usd='0.0023113'; latency_ms=0; first_token_ms=NULL; duration_ms=NULL; status_code=200; error_message=NULL; session_id='s1'; provider_type='opencode_session'; is_streaming=1; cost_multiplier='1.0'; created_at=1775390400; data_source='opencode_session'\n",
        "request_id='opencode_session:s1:m_priced_locally'; provider_id='_opencode_session'; app_type='opencode'; model='gpt-5.4'; request_model='gpt-5.4'; pricing_model=NULL; input_tokens=1000; output_tokens=250; cache_read_tokens=300; cache_creation_tokens=40; input_token_semantics=0; input_cost_usd='0.0025'; output_cost_usd='0.00375'; cache_read_cost_usd='0.000075'; cache_creation_cost_usd='0'; total_cost_usd='0.006325'; latency_ms=0; first_token_ms=NULL; duration_ms=NULL; status_code=200; error_message=NULL; session_id='s1'; provider_type='opencode_session'; is_streaming=1; cost_multiplier='1.0'; created_at=1775390460; data_source='opencode_session'\n",
    );

    #[test]
    fn characterize_opencode_session_writes() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::dump_request_log_rows;
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        create_opencode_db(&oc_path, "s1");
        add_characterization_messages(&oc_path);
        set_mtime_secs(&oc_path, 1_900_000_000);
        take_notify_count();

        let result = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((result.imported, result.skipped), (2, 0));
        // DATA-18：与其他来源一致，写入了行就通知前端（此前 OpenCode 从不通知）；
        // DATA-06：每次数据库同步至多通知一次（此前逐行通知）
        assert_eq!(take_notify_count(), 1);

        let rows = dump_request_log_rows(&db)?;
        assert_eq!(rows, OPENCODE_GOLDEN_ROWS, "actual rows:\n{rows}");
        Ok(())
    }

    #[test]
    fn characterize_opencode_insert_that_writes_nothing() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::{
            make_request_log_inserts_noop, request_log_count,
        };
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        make_request_log_inserts_noop(&db)?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        create_opencode_db(&oc_path, "s1");
        add_characterization_messages(&oc_path);
        set_mtime_secs(&oc_path, 1_900_000_000);
        take_notify_count();

        // INSERT 未写入任何行时计为 skipped、不通知
        let result = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((result.imported, result.skipped), (0, 2));
        assert_eq!(take_notify_count(), 0);
        assert_eq!(request_log_count(&db)?, 0);
        Ok(())
    }

    #[test]
    fn test_resumed_old_opencode_session_does_not_reimport_pruned_messages() -> Result<(), AppError>
    {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        create_opencode_db(&oc_path, "s1");
        add_opencode_message(&oc_path, "s1", "m_old", ms_days_ago(40));
        add_opencode_message(&oc_path, "s1", "m_recent", ms_days_ago(1));
        set_mtime_secs(&oc_path, 1_900_000_000);

        let first = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((first.imported, first.skipped), (2, 0));
        assert!(first.errors.is_empty());

        assert_eq!(db.rollup_and_prune(30)?, 1);
        let rollups_before = rollup_sums(&db)?;
        assert!(!request_exists(&db, "opencode_session:s1:m_old")?);

        // `opencode -s` 续写旧会话：会话水位前移，重查该会话的全部消息
        add_opencode_message(&oc_path, "s1", "m_new", ms_days_ago(0));
        set_mtime_secs(&oc_path, 1_900_000_100);

        let second = sync_opencode_db(&db, &oc_path)?;
        assert_eq!(
            (second.imported, second.skipped),
            (1, 2),
            "只导入新消息；已剪枝的旧消息与已存在的近期消息均跳过"
        );
        assert!(
            !request_exists(&db, "opencode_session:s1:m_old")?,
            "已剪枝的历史不得被重新导入"
        );
        assert!(request_exists(&db, "opencode_session:s1:m_new")?);
        assert_eq!(rollup_sums(&db)?, rollups_before, "旧日 rollup 不得变化");
        Ok(())
    }

    #[test]
    fn test_session_with_stuck_incomplete_message_does_not_reimport_pruned_messages(
    ) -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        let oc_key = oc_path.to_string_lossy().to_string();
        create_opencode_db(&oc_path, "s1");
        add_opencode_message(&oc_path, "s1", "m_old", ms_days_ago(40));
        // 永远停在未完成状态的消息（如 CLI 被强杀）：会话水位因此始终不推进
        let stuck_ms = ms_days_ago(1);
        add_opencode_message_data(
            &oc_path,
            "s1",
            "m_stuck",
            serde_json::json!({
                "role": "assistant",
                "tokens": { "input": 10, "output": 1, "reasoning": 0,
                            "cache": { "read": 0, "write": 0 } },
                "modelID": "deepseek-v4-pro",
                "time": { "created": stuck_ms }
            }),
        );
        set_mtime_secs(&oc_path, 1_900_000_000);

        let first = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((first.imported, first.skipped), (1, 0));
        assert_eq!(
            get_sync_state(&db, &format!("{oc_key}:s1"))?,
            (0, SESSION_SEEN_MARKER),
            "未推进水位，但记下已同步过"
        );

        assert_eq!(db.rollup_and_prune(30)?, 1);
        let rollups_before = rollup_sums(&db)?;

        add_opencode_message(&oc_path, "s1", "m_new", ms_days_ago(0));
        set_mtime_secs(&oc_path, 1_900_000_100);

        let second = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((second.imported, second.skipped), (1, 1));
        assert!(
            !request_exists(&db, "opencode_session:s1:m_old")?,
            "已剪枝的历史不得被重新导入"
        );
        assert!(request_exists(&db, "opencode_session:s1:m_new")?);
        assert_eq!(rollup_sums(&db)?, rollups_before, "旧日 rollup 不得变化");
        Ok(())
    }

    #[test]
    fn test_opencode_deterministic_row_error_advances_state() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute_batch(
                "CREATE TRIGGER fail_bad_row BEFORE INSERT ON proxy_request_logs
                 WHEN NEW.request_id = 'opencode_session:s1:m_bad'
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )?;
        }
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        let oc_key = oc_path.to_string_lossy().to_string();
        create_opencode_db(&oc_path, "s1");
        let created_ms = ms_days_ago(1);
        add_opencode_message(&oc_path, "s1", "m_ok", created_ms);
        add_opencode_message(&oc_path, "s1", "m_bad", created_ms + 1);
        set_mtime_secs(&oc_path, 1_900_000_000);

        // DATA-06 行为变化：确定性的单行错误只跳过该行，会话与文件级状态照常推进
        // （此前任一行出错都不推进，该行每 60 秒重试一次、永远失败）
        let result = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((result.imported, result.skipped), (1, 1));
        assert!(result.errors.is_empty(), "errors: {:?}", result.errors);
        assert!(request_exists(&db, "opencode_session:s1:m_ok")?);
        assert!(!request_exists(&db, "opencode_session:s1:m_bad")?);
        // 会话水位 = 最新消息的 time_updated（created + 1000）
        assert_eq!(
            get_sync_state(&db, &format!("{oc_key}:s1"))?,
            (created_ms + 1 + 1000, 0)
        );
        assert!(get_sync_state(&db, &oc_key)?.0 > 0, "文件级状态必须推进");

        // 下一轮：数据库未变化，不再重试失败的行
        let again = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((again.imported, again.skipped), (0, 0));
        Ok(())
    }

    #[test]
    fn test_opencode_transient_failure_keeps_session_and_file_state() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::{clear_commit_hook, fail_nth_commit};

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        let oc_key = oc_path.to_string_lossy().to_string();
        create_opencode_db(&oc_path, "s1");
        add_opencode_message(&oc_path, "s1", "m1", ms_days_ago(1));
        set_mtime_secs(&oc_path, 1_900_000_000);

        // 会话批次（含会话级状态）提交失败：会话与文件级状态都不推进
        fail_nth_commit(&db, 1)?;
        let failed = sync_opencode_db(&db, &oc_path)?;
        assert_eq!(failed.imported, 0);
        assert_eq!(failed.errors.len(), 1, "errors: {:?}", failed.errors);
        assert_eq!(get_sync_state(&db, &format!("{oc_key}:s1"))?, (0, 0));
        assert_eq!(get_sync_state(&db, &oc_key)?, (0, 0));

        clear_commit_hook(&db)?;
        let retried = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((retried.imported, retried.skipped), (1, 0));
        assert!(retried.errors.is_empty());
        assert!(get_sync_state(&db, &oc_key)?.0 > 0);
        Ok(())
    }

    #[test]
    fn test_opencode_notifies_even_if_file_state_write_fails() -> Result<(), AppError> {
        use crate::services::session_usage::test_support::{clear_commit_hook, fail_nth_commit};
        use crate::usage_events::test_support::take_notify_count;

        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        create_opencode_db(&oc_path, "s1");
        add_opencode_message(&oc_path, "s1", "m1", ms_days_ago(1));
        set_mtime_secs(&oc_path, 1_900_000_000);
        take_notify_count();

        // 第 1 次提交是会话批次（行 + 会话级状态），第 2 次是文件级状态：让后者失败。
        // 行已提交，提前返回 Err 时也必须通知前端。
        fail_nth_commit(&db, 2)?;
        assert!(sync_opencode_db(&db, &oc_path).is_err());
        clear_commit_hook(&db)?;
        assert!(request_exists(&db, "opencode_session:s1:m1")?);
        assert_eq!(take_notify_count(), 1);
        Ok(())
    }

    #[test]
    fn test_first_import_of_old_opencode_session_imports_history() -> Result<(), AppError> {
        let db = Database::memory()?;
        let tmp = tempdir().unwrap();
        let oc_path = tmp.path().join("opencode.db");
        create_opencode_db(&oc_path, "s1");
        add_opencode_message(&oc_path, "s1", "m_old", ms_days_ago(40));
        set_mtime_secs(&oc_path, 1_900_000_000);

        let result = sync_opencode_db(&db, &oc_path)?;
        assert_eq!((result.imported, result.skipped), (1, 0));
        assert!(request_exists(&db, "opencode_session:s1:m_old")?);
        Ok(())
    }

    #[test]
    fn test_parse_message_data_full() {
        let json: serde_json::Value = serde_json::json!({
            "role": "assistant",
            "cost": 0.0023113,
            "tokens": {
                "total": 56554,
                "input": 3272,
                "output": 383,
                "reasoning": 419,
                "cache": {
                    "write": 0,
                    "read": 52480
                }
            },
            "modelID": "deepseek-v4-pro",
            "providerID": "deepseek",
            "time": {
                "created": 1779755333700i64,
                "completed": 1779755350639i64
            }
        });
        let data = parse_message_data(&json).unwrap();
        assert_eq!(data.input_tokens, 3272);
        assert_eq!(data.output_tokens, 383);
        assert_eq!(data.reasoning_tokens, 419);
        assert_eq!(data.cache_read_tokens, 52480);
        assert_eq!(data.cache_write_tokens, 0);
        assert!((data.cost - 0.0023113).abs() < 1e-10);
        assert_eq!(data.model_id, "deepseek-v4-pro");
        assert_eq!(data.timestamp_ms, 1779755333700);
    }

    #[test]
    fn test_parse_message_data_missing_cache() {
        let json: serde_json::Value = serde_json::json!({
            "role": "assistant",
            "cost": 0.0,
            "tokens": {
                "input": 1000,
                "output": 200
            },
            "modelID": "mimo-v2.5-pro",
            "time": { "created": 1779755333700i64 }
        });
        let data = parse_message_data(&json).unwrap();
        assert_eq!(data.input_tokens, 1000);
        assert_eq!(data.output_tokens, 200);
        assert_eq!(data.reasoning_tokens, 0);
        assert_eq!(data.cache_read_tokens, 0);
        assert_eq!(data.cache_write_tokens, 0);
    }

    #[test]
    fn test_parse_message_data_skips_zero_tokens() {
        let json: serde_json::Value = serde_json::json!({
            "role": "assistant",
            "tokens": {
                "input": 0,
                "output": 0,
                "reasoning": 0,
                "cache": { "read": 0, "write": 0 }
            },
            "modelID": "test"
        });
        assert!(parse_message_data(&json).is_none());
    }

    #[test]
    fn test_parse_message_data_ignores_role() {
        // parse_message_data does not filter by role; that's the caller's job
        let json: serde_json::Value = serde_json::json!({
            "role": "user",
            "tokens": { "input": 100, "output": 0 }
        });
        let data = parse_message_data(&json).unwrap();
        assert_eq!(data.input_tokens, 100);
    }

    #[test]
    fn test_query_assistant_messages_skips_incomplete() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);",
        )
        .unwrap();

        let done = serde_json::json!({
            "role": "assistant",
            "tokens": { "input": 1000, "output": 200 },
            "modelID": "m",
            "time": { "created": 1, "completed": 2 }
        })
        .to_string();
        let in_progress = serde_json::json!({
            "role": "assistant",
            "tokens": { "input": 500, "output": 0 },
            "modelID": "m",
            "time": { "created": 3 }
        })
        .to_string();

        conn.execute(
            "INSERT INTO message VALUES ('done', 's1', 1, ?1), ('wip', 's1', 2, ?2)",
            rusqlite::params![done, in_progress],
        )
        .unwrap();

        let result = query_assistant_messages(&conn, "s1").unwrap();
        // 只返回已完成（带 time.completed）的消息，半截的被跳过
        assert_eq!(result.messages.len(), 1);
        assert_eq!(result.messages[0].0, "done");
        assert!(result.has_incomplete_usage);
    }

    #[test]
    fn test_query_sessions_uses_message_update_watermark() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id TEXT, time_updated INTEGER);
             CREATE TABLE message (
                 id TEXT,
                 session_id TEXT,
                 time_created INTEGER,
                 time_updated INTEGER,
                 data TEXT
             );
             INSERT INTO session VALUES ('s1', 100);
             INSERT INTO message VALUES ('m1', 's1', 90, 200, '{}');",
        )
        .unwrap();

        let sessions = query_sessions(&conn).unwrap();
        assert_eq!(sessions, vec![("s1".to_string(), 200)]);
    }
}

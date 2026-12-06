//! 会话用量行写入器：Claude / Codex / Gemini / OpenCode 四个会话解析器共用。
//!
//! 解析器只负责把各自的文件/数据库解析成 [`SessionUsageRow`]（含 `created_at`），
//! 去重判定、费用计算、写入 `proxy_request_logs` 与前端通知都在这里统一完成：
//!
//! - 去重：[`WritePolicy::Immutable`]（Codex、OpenCode）沿用
//!   [`should_skip_session_insert`]：同 `request_id` 已存在或命中 proxy 行即跳过；
//!   [`WritePolicy::Upgradable`]（Claude、Gemini）走 [`decide_session_write`]，
//!   允许把本源已有行升级为更完整的用量（output 单调不减，绝不改写他源行）。
//! - 费用：统一 `CostCalculator::calculate_for_app(app_type, ..)`；OpenCode 自带
//!   费用时通过 `cost_override` 整体记入 `total_cost_usd`。
//! - 计数：只有真正写入（[`WriteOutcome::Inserted`] / [`WriteOutcome::Updated`]）
//!   才算 imported，未写入任何行的 INSERT 记为 [`WriteOutcome::Skipped`]。
//! - 通知：任一来源只要改动了行就调用 `notify_log_recorded()`。
//!
//! `input_token_semantics` 保持列默认值（未在此设置）。

use crate::error::AppError;
use crate::proxy::usage::calculator::CostCalculator;
use crate::proxy::usage::parser::TokenUsage;
use crate::services::usage_stats::{
    find_model_pricing, has_matching_proxy_usage_log, should_skip_session_insert, DedupKey,
};
use rusqlite::{params, Connection, OptionalExtension};
use rust_decimal::Decimal;
use std::time::SystemTime;

/// 已有同 `request_id` 行时的处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WritePolicy {
    /// 行一经写入即不可变（Codex 的 delta 行、OpenCode 只导入已完成消息）。
    Immutable,
    /// 允许升级本源已有行（Claude 流式快照、Gemini 全量重读）。
    Upgradable,
}

/// 会话日志来源：决定写入行的固定列与去重策略。
#[derive(Debug, Clone, Copy)]
pub(crate) struct SessionSource {
    pub provider_id: &'static str,
    pub app_type: &'static str,
    pub data_source: &'static str,
    pub provider_type: &'static str,
    pub write_policy: WritePolicy,
    /// 查找定价前对模型名的额外归一化（Codex 沿用其模型名归一化）。
    pub pricing_model_normalizer: Option<fn(&str) -> String>,
}

pub(crate) const CLAUDE: SessionSource = SessionSource {
    provider_id: "_session",
    app_type: "claude",
    data_source: "session_log",
    provider_type: "session_log",
    write_policy: WritePolicy::Upgradable,
    pricing_model_normalizer: None,
};

pub(crate) const CODEX: SessionSource = SessionSource {
    provider_id: "_codex_session",
    app_type: "codex",
    data_source: "codex_session",
    provider_type: "codex_session",
    write_policy: WritePolicy::Immutable,
    pricing_model_normalizer: Some(crate::services::session_usage_codex::normalize_codex_model),
};

pub(crate) const GEMINI: SessionSource = SessionSource {
    provider_id: "_gemini_session",
    app_type: "gemini",
    data_source: "gemini_session",
    provider_type: "gemini_session",
    write_policy: WritePolicy::Upgradable,
    pricing_model_normalizer: None,
};

pub(crate) const OPENCODE: SessionSource = SessionSource {
    provider_id: "_opencode_session",
    app_type: "opencode",
    data_source: "opencode_session",
    provider_type: "opencode_session",
    write_policy: WritePolicy::Immutable,
    pricing_model_normalizer: None,
};

/// 解析器产出的一条会话用量。
#[derive(Debug, Clone)]
pub(crate) struct SessionUsageRow<'a> {
    pub request_id: &'a str,
    pub model: &'a str,
    pub input: u32,
    pub output: u32,
    pub cache_read: u32,
    pub cache_creation: u32,
    pub session_id: Option<&'a str>,
    /// epoch 秒，由解析器计算（RFC3339 来源用 [`parse_session_timestamp`]）。
    pub created_at: i64,
    /// 来源自带的总费用（OpenCode）；`Some` 时不再按定价计算。
    pub cost_override: Option<Decimal>,
}

/// 写入结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteOutcome {
    Inserted,
    Updated,
    Skipped,
}

impl WriteOutcome {
    /// 是否计入同步结果的 `imported`。
    pub(crate) fn is_imported(self) -> bool {
        matches!(self, WriteOutcome::Inserted | WriteOutcome::Updated)
    }
}

/// 可升级来源的写入决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionWrite {
    /// 无同 `request_id` 行，且无匹配的 proxy 行：新插入。
    Insert,
    /// 已有本数据源的同 `request_id` 行，且新值更完整：原地升级。
    Update,
    /// 其余情况：不写。
    Skip,
}

/// 决定一条可升级来源的 session 用量应插入、升级已有行还是跳过。
///
/// Claude Code 会为同一 `message.id` 先写 `message_start` 快照（output 很小、
/// 无 stop_reason），再写最终块。增量同步若恰好落在两者之间，会先导入快照；
/// 下一轮只解析新增行，最终块映射到同一 `request_id`，需要据此升级旧行，
/// 否则最终 output/费用永远丢失，且快照行因 output 不等而无法与 proxy 行去重。
///
/// 规则：
/// - 已有行：数据源不是 `data_source`（如 proxy 行）→ `Skip`，绝不改写他源行；
///   `key.output_tokens` 小于已存值 → `Skip`（output 单调不减）；
///   model 与四项 token 全相同 → `Skip`；否则 `Update`。
/// - 无行：存在匹配的 proxy 行 → `Skip`，否则 `Insert`。
fn decide_session_write(
    conn: &Connection,
    request_id: &str,
    data_source: &str,
    key: &DedupKey,
) -> Result<SessionWrite, AppError> {
    let existing = conn
        .query_row(
            "SELECT COALESCE(data_source, 'proxy'), model, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
            params![request_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::Database(format!("查询已有 session 行失败: {e}")))?;

    let Some((existing_source, model, input, output, cache_read, cache_creation)) = existing else {
        return Ok(if has_matching_proxy_usage_log(conn, key)? {
            SessionWrite::Skip
        } else {
            SessionWrite::Insert
        });
    };

    if existing_source != data_source || i64::from(key.output_tokens) < output {
        return Ok(SessionWrite::Skip);
    }

    let unchanged = model.as_deref() == Some(key.model)
        && input == i64::from(key.input_tokens)
        && output == i64::from(key.output_tokens)
        && cache_read == i64::from(key.cache_read_tokens)
        && cache_creation == i64::from(key.cache_creation_tokens);
    Ok(if unchanged {
        SessionWrite::Skip
    } else {
        SessionWrite::Update
    })
}

/// RFC3339 时间戳 → epoch 秒；缺失或无法解析时回落为当前时间。
pub(crate) fn parse_session_timestamp(timestamp: Option<&str>) -> i64 {
    timestamp
        .and_then(|ts| {
            chrono::DateTime::parse_from_rfc3339(ts)
                .ok()
                .map(|dt| dt.timestamp())
        })
        .unwrap_or_else(now_epoch_secs)
}

pub(crate) fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 写入 proxy_request_logs 的五个费用列（字符串形式的 Decimal）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct CostColumns {
    input: String,
    output: String,
    cache_read: String,
    cache_creation: String,
    total: String,
}

impl CostColumns {
    fn zero_with_total(total: String) -> Self {
        Self {
            input: "0".to_string(),
            output: "0".to_string(),
            cache_read: "0".to_string(),
            cache_creation: "0".to_string(),
            total,
        }
    }
}

/// 计算一条会话用量的费用列。
///
/// `cost_override` 优先（来源给出的是聚合总价，无法拆分，只记入 total）；
/// 否则按定价表 + `calculate_for_app(app_type)` 计算；找不到定价时全为 "0"
/// （后续由定价回填补齐）。
fn compute_session_costs(
    conn: &Connection,
    source: &SessionSource,
    row: &SessionUsageRow,
) -> CostColumns {
    if let Some(total) = row.cost_override {
        return CostColumns::zero_with_total(total.to_string());
    }

    let pricing_model = match source.pricing_model_normalizer {
        Some(normalize) => normalize(row.model),
        None => row.model.to_string(),
    };
    let Some(pricing) = find_model_pricing(conn, &pricing_model) else {
        return CostColumns::zero_with_total("0".to_string());
    };

    let usage = TokenUsage {
        input_tokens: row.input,
        output_tokens: row.output,
        cache_read_tokens: row.cache_read,
        cache_creation_tokens: row.cache_creation,
        model: Some(row.model.to_string()),
        message_id: None,
    };
    let cost = CostCalculator::calculate_for_app(source.app_type, &usage, &pricing, Decimal::ONE);
    CostColumns {
        input: cost.input_cost.to_string(),
        output: cost.output_cost.to_string(),
        cache_read: cost.cache_read_cost.to_string(),
        cache_creation: cost.cache_creation_cost.to_string(),
        total: cost.total_cost.to_string(),
    }
}

/// 把一条会话用量写入 proxy_request_logs（插入、升级或跳过）。
///
/// 调用方需持有数据库连接锁；本函数在同一连接上完成判定与写入。
pub(crate) fn write_session_row(
    conn: &Connection,
    source: &SessionSource,
    row: &SessionUsageRow,
) -> Result<WriteOutcome, AppError> {
    let key = DedupKey {
        app_type: source.app_type,
        model: row.model,
        input_tokens: row.input,
        output_tokens: row.output,
        cache_read_tokens: row.cache_read,
        cache_creation_tokens: row.cache_creation,
        created_at: row.created_at,
    };
    let decision = match source.write_policy {
        WritePolicy::Immutable => {
            if should_skip_session_insert(conn, row.request_id, &key)? {
                SessionWrite::Skip
            } else {
                SessionWrite::Insert
            }
        }
        WritePolicy::Upgradable => {
            decide_session_write(conn, row.request_id, source.data_source, &key)?
        }
    };

    let outcome = match decision {
        SessionWrite::Skip => return Ok(WriteOutcome::Skipped),
        SessionWrite::Insert => insert_row(conn, source, row)?,
        SessionWrite::Update => update_row(conn, source, row)?,
    };
    if outcome.is_imported() {
        crate::usage_events::notify_log_recorded();
    }
    Ok(outcome)
}

fn insert_row(
    conn: &Connection,
    source: &SessionSource,
    row: &SessionUsageRow,
) -> Result<WriteOutcome, AppError> {
    let costs = compute_session_costs(conn, source, row);
    let inserted = conn
        .execute(
            "INSERT OR IGNORE INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, first_token_ms, status_code, error_message, session_id,
                provider_type, is_streaming, cost_multiplier, created_at, data_source
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                      ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
            params![
                row.request_id,
                source.provider_id,
                source.app_type,
                row.model,
                row.model, // request_model = model
                row.input,
                row.output,
                row.cache_read,
                row.cache_creation,
                costs.input,
                costs.output,
                costs.cache_read,
                costs.cache_creation,
                costs.total,
                0i64,                   // latency_ms: 会话日志无此数据
                Option::<i64>::None,    // first_token_ms
                200i64,                 // status_code: 产生计费 token 即视为成功
                Option::<String>::None, // error_message
                row.session_id,
                source.provider_type,
                1i64,  // is_streaming
                "1.0", // cost_multiplier
                row.created_at,
                source.data_source,
            ],
        )
        .map_err(|e| {
            AppError::Database(format!("插入 {} 会话日志失败: {e}", source.data_source))
        })?;

    Ok(if inserted > 0 {
        WriteOutcome::Inserted
    } else {
        WriteOutcome::Skipped
    })
}

/// 升级本源已有行：只改用量与费用，保留 created_at / session_id，让去重时间窗
/// 继续锚定在请求开始时刻。data_source 条件确保绝不改写他源行，output 条件在
/// SQL 层再兜底一次单调性。
fn update_row(
    conn: &Connection,
    source: &SessionSource,
    row: &SessionUsageRow,
) -> Result<WriteOutcome, AppError> {
    let costs = compute_session_costs(conn, source, row);
    let updated = conn
        .execute(
            "UPDATE proxy_request_logs SET
                model = ?1, request_model = ?1,
                input_tokens = ?2, output_tokens = ?3,
                cache_read_tokens = ?4, cache_creation_tokens = ?5,
                input_cost_usd = ?6, output_cost_usd = ?7, cache_read_cost_usd = ?8,
                cache_creation_cost_usd = ?9, total_cost_usd = ?10
             WHERE request_id = ?11 AND data_source = ?12 AND output_tokens <= ?3",
            params![
                row.model,
                row.input,
                row.output,
                row.cache_read,
                row.cache_creation,
                costs.input,
                costs.output,
                costs.cache_read,
                costs.cache_creation,
                costs.total,
                row.request_id,
                source.data_source,
            ],
        )
        .map_err(|e| {
            AppError::Database(format!("更新 {} 会话日志失败: {e}", source.data_source))
        })?;

    Ok(if updated > 0 {
        WriteOutcome::Updated
    } else {
        WriteOutcome::Skipped
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::{lock_conn, Database};
    use crate::usage_events::test_support::take_notify_count;

    /// 手工写入一行（任意 data_source），token 为 (input, output, cache_read, cache_creation)。
    fn insert_log(
        conn: &Connection,
        request_id: &str,
        app_type: &str,
        data_source: &str,
        model: &str,
        tokens: (i64, i64, i64, i64),
        created_at: i64,
    ) -> Result<(), AppError> {
        let (input, output, cache_read, cache_creation) = tokens;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                total_cost_usd, latency_ms, status_code, created_at, data_source
            ) VALUES (?1, 'p1', ?2, ?3, ?3, ?4, ?5, ?6, ?7, '0.01', 100, 200, ?8, ?9)",
            params![
                request_id,
                app_type,
                model,
                input,
                output,
                cache_read,
                cache_creation,
                created_at,
                data_source
            ],
        )?;
        Ok(())
    }

    /// (model, output_tokens, total_cost_usd, created_at, session_id, data_source)
    type StoredRow = (String, i64, String, i64, Option<String>, String);

    fn stored_row(conn: &Connection, request_id: &str) -> Result<StoredRow, AppError> {
        Ok(conn.query_row(
            "SELECT model, output_tokens, total_cost_usd, created_at, session_id, data_source
             FROM proxy_request_logs WHERE request_id = ?1",
            [request_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )?)
    }

    fn row_count(conn: &Connection) -> Result<i64, AppError> {
        Ok(
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?,
        )
    }

    fn sample_row(request_id: &str, output: u32) -> SessionUsageRow<'_> {
        SessionUsageRow {
            request_id,
            model: "claude-sonnet-4-5",
            input: 3,
            output,
            cache_read: 5000,
            cache_creation: 10000,
            session_id: Some("session-1"),
            created_at: 1_775_390_400,
            cost_override: None,
        }
    }

    #[test]
    fn test_parse_session_timestamp() {
        assert_eq!(
            parse_session_timestamp(Some("2026-04-05T12:00:00Z")),
            1_775_390_400
        );
        assert_eq!(
            parse_session_timestamp(Some("2026-04-05T20:00:00+08:00")),
            1_775_390_400
        );

        // 无效或缺失：回落为当前时间
        for input in [Some("not a timestamp"), Some(""), None] {
            let before = now_epoch_secs();
            let parsed = parse_session_timestamp(input);
            let after = now_epoch_secs();
            assert!(
                (before..=after).contains(&parsed),
                "{input:?} -> {parsed} not in [{before}, {after}]"
            );
        }
    }

    #[test]
    fn test_write_session_row_inserts_and_notifies() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        take_notify_count();

        let row = sample_row("session:msg_insert", 150);
        assert_eq!(
            write_session_row(&conn, &CLAUDE, &row)?,
            WriteOutcome::Inserted
        );
        assert_eq!(take_notify_count(), 1);

        let (model, output, total_cost, created_at, session_id, data_source) =
            stored_row(&conn, "session:msg_insert")?;
        assert_eq!(model, "claude-sonnet-4-5");
        assert_eq!(output, 150);
        assert_ne!(total_cost, "0", "seeded pricing must produce a cost");
        assert_eq!(created_at, 1_775_390_400);
        assert_eq!(session_id.as_deref(), Some("session-1"));
        assert_eq!(data_source, "session_log");
        Ok(())
    }

    #[test]
    fn test_write_session_row_skips_on_proxy_match() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        // 同一次调用经代理记录的用量（各 app 一条），时间在去重窗口内
        for app_type in ["claude", "codex"] {
            insert_log(
                &conn,
                &format!("proxy-{app_type}"),
                app_type,
                "proxy",
                "claude-sonnet-4-5",
                (3, 150, 5000, 10000),
                1_775_390_400 + 5,
            )?;
        }
        take_notify_count();

        // 可升级（Claude）与不可变（Codex）两种策略都按 proxy 指纹跳过
        for source in [&CLAUDE, &CODEX] {
            let request_id = format!("{}:msg_dup", source.data_source);
            assert_eq!(
                write_session_row(&conn, source, &sample_row(&request_id, 150))?,
                WriteOutcome::Skipped,
                "{}",
                source.data_source
            );
        }
        assert_eq!(take_notify_count(), 0);
        assert_eq!(row_count(&conn)?, 2);
        Ok(())
    }

    #[test]
    fn test_write_session_row_upgradable_update() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        assert_eq!(
            write_session_row(&conn, &CLAUDE, &sample_row("session:msg_up", 1))?,
            WriteOutcome::Inserted
        );
        let (_, _, snapshot_cost, created_at, _, _) = stored_row(&conn, "session:msg_up")?;
        take_notify_count();

        // 最终块：created_at 不同也不改写原值
        let mut final_row = sample_row("session:msg_up", 1349);
        final_row.created_at += 30;
        assert_eq!(
            write_session_row(&conn, &CLAUDE, &final_row)?,
            WriteOutcome::Updated
        );
        assert_eq!(take_notify_count(), 1);
        let (_, output, final_cost, final_created_at, _, _) = stored_row(&conn, "session:msg_up")?;
        assert_eq!(output, 1349);
        assert_ne!(final_cost, snapshot_cost);
        assert_eq!(final_created_at, created_at);

        // 相同值 / 更小 output：跳过且不通知
        assert_eq!(
            write_session_row(&conn, &CLAUDE, &final_row)?,
            WriteOutcome::Skipped
        );
        assert_eq!(
            write_session_row(&conn, &CLAUDE, &sample_row("session:msg_up", 2))?,
            WriteOutcome::Skipped
        );
        assert_eq!(take_notify_count(), 0);
        assert_eq!(stored_row(&conn, "session:msg_up")?.1, 1349);
        Ok(())
    }

    #[test]
    fn test_write_session_row_immutable_skips_existing() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        let mut row = sample_row("codex_session:thread-v1:t:1", 10);
        row.model = "gpt-5.4";
        assert_eq!(
            write_session_row(&conn, &CODEX, &row)?,
            WriteOutcome::Inserted
        );
        take_notify_count();

        // 同 request_id 的更大用量也不改写不可变行
        row.output = 99;
        assert_eq!(
            write_session_row(&conn, &CODEX, &row)?,
            WriteOutcome::Skipped
        );
        assert_eq!(take_notify_count(), 0);
        assert_eq!(stored_row(&conn, "codex_session:thread-v1:t:1")?.1, 10);
        Ok(())
    }

    #[test]
    fn test_write_session_row_never_touches_foreign_data_source() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        insert_log(
            &conn,
            "session:msg_x",
            "claude",
            "proxy",
            "claude-sonnet-4-5",
            (3, 1, 5000, 10000),
            1000,
        )?;

        assert_eq!(
            write_session_row(&conn, &CLAUDE, &sample_row("session:msg_x", 1349))?,
            WriteOutcome::Skipped
        );
        let (_, output, cost, created_at, _, data_source) = stored_row(&conn, "session:msg_x")?;
        assert_eq!(
            (output, cost.as_str(), created_at, data_source.as_str()),
            (1, "0.01", 1000, "proxy")
        );
        Ok(())
    }

    #[test]
    fn test_write_session_row_cost_override() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        let mut row = sample_row("opencode_session:s1:m1", 10);
        row.model = "gpt-5.4";
        row.cost_override = Some(Decimal::new(23113, 7));
        assert_eq!(
            write_session_row(&conn, &OPENCODE, &row)?,
            WriteOutcome::Inserted
        );

        let costs: (String, String, String, String, String) = conn.query_row(
            "SELECT input_cost_usd, output_cost_usd, cache_read_cost_usd,
                    cache_creation_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'opencode_session:s1:m1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        assert_eq!(
            costs,
            (
                "0".to_string(),
                "0".to_string(),
                "0".to_string(),
                "0".to_string(),
                "0.0023113".to_string()
            )
        );
        Ok(())
    }

    #[test]
    fn test_write_session_row_insert_that_writes_nothing_is_skipped() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        conn.execute_batch(
            "CREATE TRIGGER noop_insert BEFORE INSERT ON proxy_request_logs
             BEGIN SELECT RAISE(IGNORE); END;",
        )?;
        take_notify_count();

        for source in [&CLAUDE, &CODEX, &GEMINI, &OPENCODE] {
            let request_id = format!("{}:noop", source.data_source);
            let row = sample_row(&request_id, 10);
            assert_eq!(
                write_session_row(&conn, source, &row)?,
                WriteOutcome::Skipped,
                "{}",
                source.data_source
            );
        }
        assert_eq!(take_notify_count(), 0);
        assert_eq!(row_count(&conn)?, 0);
        Ok(())
    }

    #[test]
    fn test_decide_session_write_table() -> Result<(), AppError> {
        // (案例名, 预置行, 传入的 model/input/output/cache_read/cache_creation, 期望决策)
        // 预置行: (data_source, model, input, output, cache_read, cache_creation, created_at)
        type Seed = (&'static str, &'static str, i64, i64, i64, i64, i64);
        type Incoming = (&'static str, u32, u32, u32, u32);
        type Case = (
            &'static str,
            Vec<(&'static str, Seed)>,
            Incoming,
            SessionWrite,
        );
        let cases: Vec<Case> = vec![
            (
                "no row",
                vec![],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Insert,
            ),
            (
                "no row but matching proxy row",
                vec![(
                    "proxy-other-id",
                    ("proxy", "claude-sonnet-4-5", 100, 20, 10, 5, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Skip,
            ),
            (
                "same values",
                vec![(
                    "session:msg_1",
                    ("session_log", "claude-sonnet-4-5", 100, 20, 10, 5, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Skip,
            ),
            (
                "bigger output",
                vec![(
                    "session:msg_1",
                    ("session_log", "claude-sonnet-4-5", 100, 1, 10, 5, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Update,
            ),
            (
                "same output, changed cache",
                vec![(
                    "session:msg_1",
                    ("session_log", "claude-sonnet-4-5", 100, 20, 10, 0, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Update,
            ),
            (
                "same tokens, changed model",
                vec![(
                    "session:msg_1",
                    ("session_log", "unknown", 100, 20, 10, 5, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Update,
            ),
            (
                "smaller output",
                vec![(
                    "session:msg_1",
                    ("session_log", "claude-sonnet-4-5", 100, 1349, 10, 5, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Skip,
            ),
            (
                "foreign source",
                vec![(
                    "session:msg_1",
                    ("proxy", "claude-sonnet-4-5", 100, 1, 10, 5, 1000),
                )],
                ("claude-sonnet-4-5", 100, 20, 10, 5),
                SessionWrite::Skip,
            ),
        ];

        for (name, seeds, incoming, expected) in cases {
            let db = Database::memory()?;
            let conn = lock_conn!(db.conn);
            for (request_id, (source, model, input, output, cr, cc, created_at)) in seeds {
                insert_log(
                    &conn,
                    request_id,
                    "claude",
                    source,
                    model,
                    (input, output, cr, cc),
                    created_at,
                )?;
            }
            let (model, input, output, cache_read, cache_creation) = incoming;
            let key = DedupKey {
                app_type: "claude",
                model,
                input_tokens: input,
                output_tokens: output,
                cache_read_tokens: cache_read,
                cache_creation_tokens: cache_creation,
                created_at: 1000,
            };
            let decision = decide_session_write(&conn, "session:msg_1", "session_log", &key)?;
            assert_eq!(decision, expected, "case: {name}");
        }

        Ok(())
    }
}

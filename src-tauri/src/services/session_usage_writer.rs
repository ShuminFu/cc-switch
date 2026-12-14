//! Shared writer for session-sourced usage rows (CCS-142).
//!
//! Claude, Codex, Gemini and OpenCode session parsers all build a
//! [`SessionUsageRow`] and hand it here. The writer computes the cost once,
//! applies proxy de-duplication to new rows only, and upgrades an existing row
//! when the source's [`UpgradePolicy`] says the new candidate is better. The
//! frontend is notified only when a row was inserted or updated.

use crate::error::AppError;
use crate::proxy::usage::calculator::CostCalculator;
use crate::proxy::usage::parser::TokenUsage;
use crate::services::usage_stats::{find_model_pricing, has_matching_proxy_usage_log, DedupKey};
use rusqlite::{params, Connection, OptionalExtension};
use rust_decimal::Decimal;
use std::time::SystemTime;

/// When an existing session row may be replaced by a new candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpgradePolicy {
    /// Rows never change once written (Codex per-event deltas).
    Never,
    /// Replace when the candidate is more complete: it carries a final
    /// stop_reason with different tokens, or reports more output tokens
    /// (Claude in-flight snapshots).
    MoreComplete,
    /// Replace on any token or model change (Gemini, OpenCode full re-reads).
    AnyChange,
}

/// What happened to one candidate row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteOutcome {
    Inserted,
    Updated,
    Unchanged,
    /// New row skipped because a matching proxy row already counts it.
    ProxyDuplicate,
}

impl WriteOutcome {
    /// Counts toward `SessionSyncResult.imported`.
    pub(crate) fn imported(self) -> bool {
        matches!(self, WriteOutcome::Inserted | WriteOutcome::Updated)
    }
}

/// One session-sourced usage record, ready to be written.
#[derive(Debug, Clone)]
pub(crate) struct SessionUsageRow {
    pub request_id: String,
    /// `claude`, `codex`, `gemini` or `opencode`.
    pub app_type: &'static str,
    pub model: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_creation_tokens: u32,
    pub session_id: Option<String>,
    pub created_at: i64,
    /// The source marked this record final (Claude `stop_reason`).
    pub is_final: bool,
    /// Total cost reported by the source itself (OpenCode); otherwise the
    /// cost is computed from model pricing.
    pub reported_total_cost: Option<f64>,
}

impl SessionUsageRow {
    fn provider_id(&self) -> &'static str {
        match self.app_type {
            "claude" => "_session",
            "codex" => "_codex_session",
            "gemini" => "_gemini_session",
            _ => "_opencode_session",
        }
    }

    /// `data_source` and `provider_type` value.
    fn data_source(&self) -> &'static str {
        match self.app_type {
            "claude" => "session_log",
            "codex" => "codex_session",
            "gemini" => "gemini_session",
            _ => "opencode_session",
        }
    }
}

/// Parse an RFC 3339 timestamp to seconds, defaulting to now.
pub(crate) fn created_at_or_now(timestamp: Option<&str>) -> i64 {
    timestamp
        .and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok())
        .map(|dt| dt.timestamp())
        .unwrap_or_else(now_secs)
}

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

struct Costs {
    input: String,
    output: String,
    cache_read: String,
    cache_creation: String,
    total: String,
}

fn compute_costs(conn: &Connection, row: &SessionUsageRow) -> Costs {
    let zero = || "0".to_string();
    if let Some(total) = row.reported_total_cost.filter(|c| *c > 0.0) {
        // The source's cost is an aggregate that cannot be split.
        return Costs {
            input: zero(),
            output: zero(),
            cache_read: zero(),
            cache_creation: zero(),
            total: total.to_string(),
        };
    }
    let pricing_model = if row.app_type == "codex" {
        crate::services::session_usage_codex::normalize_codex_model(&row.model)
    } else {
        row.model.clone()
    };
    let Some(pricing) = find_model_pricing(conn, &pricing_model) else {
        return Costs {
            input: zero(),
            output: zero(),
            cache_read: zero(),
            cache_creation: zero(),
            total: zero(),
        };
    };
    let usage = TokenUsage {
        input_tokens: row.input_tokens,
        output_tokens: row.output_tokens,
        cache_read_tokens: row.cache_read_tokens,
        cache_creation_tokens: row.cache_creation_tokens,
        model: Some(row.model.clone()),
        message_id: None,
    };
    let multiplier = Decimal::from(1);
    let cost = if row.app_type == "claude" {
        CostCalculator::calculate(&usage, &pricing, multiplier)
    } else {
        CostCalculator::calculate_for_app(row.app_type, &usage, &pricing, multiplier)
    };
    Costs {
        input: cost.input_cost.to_string(),
        output: cost.output_cost.to_string(),
        cache_read: cost.cache_read_cost.to_string(),
        cache_creation: cost.cache_creation_cost.to_string(),
        total: cost.total_cost.to_string(),
    }
}

struct Existing {
    data_source: Option<String>,
    model: String,
    input: u32,
    output: u32,
    cache_read: u32,
    cache_creation: u32,
}

fn should_upgrade(policy: UpgradePolicy, old: &Existing, new: &SessionUsageRow) -> bool {
    let tokens_differ = old.input != new.input_tokens
        || old.output != new.output_tokens
        || old.cache_read != new.cache_read_tokens
        || old.cache_creation != new.cache_creation_tokens;
    match policy {
        UpgradePolicy::Never => false,
        UpgradePolicy::MoreComplete => {
            new.output_tokens > old.output || (new.is_final && tokens_differ)
        }
        UpgradePolicy::AnyChange => tokens_differ || old.model != new.model,
    }
}

/// Insert or upgrade one session usage row. The only INSERT of
/// session-sourced `proxy_request_logs` rows.
pub(crate) fn write_session_usage(
    conn: &Connection,
    row: &SessionUsageRow,
    policy: UpgradePolicy,
) -> Result<WriteOutcome, AppError> {
    let existing = conn
        .query_row(
            "SELECT data_source, model, input_tokens, output_tokens, cache_read_tokens,
                    cache_creation_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
            params![row.request_id],
            |r| {
                Ok(Existing {
                    data_source: r.get(0)?,
                    model: r.get(1)?,
                    input: r.get(2)?,
                    output: r.get(3)?,
                    cache_read: r.get(4)?,
                    cache_creation: r.get(5)?,
                })
            },
        )
        .optional()
        .map_err(|e| AppError::Database(format!("查询会话日志失败: {e}")))?;

    let outcome = match existing {
        Some(old) => {
            // Never touch a row some other writer owns.
            if old.data_source.as_deref() != Some(row.data_source())
                || !should_upgrade(policy, &old, row)
            {
                return Ok(WriteOutcome::Unchanged);
            }
            let c = compute_costs(conn, row);
            conn.execute(
                "UPDATE proxy_request_logs SET
                    model = ?2, request_model = ?2,
                    input_tokens = ?3, output_tokens = ?4,
                    cache_read_tokens = ?5, cache_creation_tokens = ?6,
                    input_cost_usd = ?7, output_cost_usd = ?8, cache_read_cost_usd = ?9,
                    cache_creation_cost_usd = ?10, total_cost_usd = ?11
                 WHERE request_id = ?1",
                params![
                    row.request_id,
                    row.model,
                    row.input_tokens,
                    row.output_tokens,
                    row.cache_read_tokens,
                    row.cache_creation_tokens,
                    c.input,
                    c.output,
                    c.cache_read,
                    c.cache_creation,
                    c.total,
                ],
            )
            .map_err(|e| AppError::Database(format!("更新会话日志失败: {e}")))?;
            WriteOutcome::Updated
        }
        None => {
            let key = DedupKey {
                app_type: row.app_type,
                model: &row.model,
                input_tokens: row.input_tokens,
                output_tokens: row.output_tokens,
                cache_read_tokens: row.cache_read_tokens,
                cache_creation_tokens: row.cache_creation_tokens,
                created_at: row.created_at,
            };
            if has_matching_proxy_usage_log(conn, &key)? {
                return Ok(WriteOutcome::ProxyDuplicate);
            }
            let c = compute_costs(conn, row);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                    total_cost_usd, latency_ms, first_token_ms, status_code, error_message,
                    session_id, provider_type, is_streaming, cost_multiplier, created_at, data_source
                ) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                          0, NULL, 200, NULL, ?14, ?15, 1, '1.0', ?16, ?15)",
                params![
                    row.request_id,
                    row.provider_id(),
                    row.app_type,
                    row.model,
                    row.input_tokens,
                    row.output_tokens,
                    row.cache_read_tokens,
                    row.cache_creation_tokens,
                    c.input,
                    c.output,
                    c.cache_read,
                    c.cache_creation,
                    c.total,
                    row.session_id,
                    row.data_source(),
                    row.created_at,
                ],
            )
            .map_err(|e| AppError::Database(format!("插入会话日志失败: {e}")))?;
            WriteOutcome::Inserted
        }
    };

    crate::usage_events::notify_log_recorded();
    #[cfg(test)]
    NOTIFY_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(outcome)
}

/// Test-only count of frontend notifications sent by the writer.
#[cfg(test)]
pub(crate) static NOTIFY_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::{lock_conn, Database};

    fn row(output: u32, is_final: bool) -> SessionUsageRow {
        SessionUsageRow {
            request_id: "session:m1".into(),
            app_type: "claude",
            model: "claude-sonnet-4-5".into(),
            input_tokens: 100,
            output_tokens: output,
            cache_read_tokens: 10,
            cache_creation_tokens: 5,
            session_id: Some("s".into()),
            created_at: 1_700_000_000,
            is_final,
            reported_total_cost: None,
        }
    }

    #[test]
    fn policies_decide_upgrades() -> Result<(), AppError> {
        let db = Database::memory()?;
        let conn = lock_conn!(db.conn);
        assert_eq!(
            write_session_usage(&conn, &row(1, false), UpgradePolicy::MoreComplete)?,
            WriteOutcome::Inserted
        );
        assert_eq!(
            write_session_usage(&conn, &row(1, false), UpgradePolicy::MoreComplete)?,
            WriteOutcome::Unchanged
        );
        assert_eq!(
            write_session_usage(&conn, &row(50, true), UpgradePolicy::MoreComplete)?,
            WriteOutcome::Updated
        );
        // A stale snapshot never downgrades a final row.
        assert_eq!(
            write_session_usage(&conn, &row(1, false), UpgradePolicy::MoreComplete)?,
            WriteOutcome::Unchanged
        );
        assert_eq!(
            write_session_usage(&conn, &row(80, true), UpgradePolicy::Never)?,
            WriteOutcome::Unchanged
        );
        let output: u32 = conn
            .query_row(
                "SELECT output_tokens FROM proxy_request_logs WHERE request_id = 'session:m1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(output, 50);
        Ok(())
    }
}

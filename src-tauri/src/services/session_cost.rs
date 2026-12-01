//! Tokens and cost per session (UX-13).
//!
//! Usage rows (`proxy_request_logs`) are linked to sessions in two ways:
//!
//! 1. **Session id** (exact): the row's `session_id` equals the session's id.
//!    The proxy reads it from the client (Claude Code `metadata.user_id` /
//!    `x-claude-code-session-id`, Codex `session_id` header, ...); rows
//!    imported from Claude Code session logs carry it too.
//! 2. **Working directory + time window**: a proxied row whose session id was
//!    *generated* by the proxy (`client_session = 0`) but whose prompt named a
//!    working directory (`client_cwd`) is linked to the session of the same
//!    app whose project directory is that path and whose active period
//!    (first to last activity, ± [`WINDOW_SLACK_SECS`]) contains the request.
//!    When two or more sessions qualify the row is **not** attributed.
//!
//! Anything else stays unmatched; nothing is guessed. Rows logged before
//! v23 (`client_session` NULL) are only matched by session id.

use std::collections::HashMap;

use rust_decimal::Decimal;
use serde::Serialize;

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::session_manager::SessionMeta;

/// (session index, window start, window end) in seconds.
type Window = (usize, i64, i64);

/// Slack around a session's active period for working-directory matching.
pub const WINDOW_SLACK_SECS: i64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum CostMatch {
    SessionId,
    WorkingDirectory,
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SessionCost {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: Option<String>,
    pub requests: u32,
    #[cfg_attr(test, ts(type = "number"))]
    pub input_tokens: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub output_tokens: u64,
    /// Decimal string (USD).
    pub total_cost_usd: String,
    pub matched_by: CostMatch,
}

#[derive(Default, Clone)]
struct Acc {
    requests: u32,
    input: u64,
    output: u64,
    cost: Decimal,
    by_id: bool,
    by_cwd: bool,
}

impl Acc {
    fn add(&mut self, input: i64, output: i64, cost: &str) {
        self.requests += 1;
        self.input += input.max(0) as u64;
        self.output += output.max(0) as u64;
        self.cost += cost.parse::<Decimal>().unwrap_or_default();
    }
}

/// Proxy app that serves a session provider's traffic, for window matching.
fn proxy_app(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        "claude" => Some("claude"),
        "codex" => Some("codex"),
        "gemini" => Some("gemini"),
        "grokbuild" => Some("grokbuild"),
        _ => None,
    }
}

fn normalize_dir(dir: &str) -> String {
    let trimmed = dir.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        dir.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Seconds since the epoch from a session timestamp (milliseconds).
fn secs(ms: Option<i64>) -> Option<i64> {
    ms.map(|v| if v > 100_000_000_000 { v / 1000 } else { v })
}

pub fn session_costs(
    db: &Database,
    sessions: &[SessionMeta],
) -> Result<Vec<SessionCost>, AppError> {
    let mut acc: Vec<Acc> = vec![Acc::default(); sessions.len()];
    let conn = lock_conn!(db.conn);

    // 1. Exact session id.
    let mut by_id: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, s) in sessions.iter().enumerate() {
        if !s.session_id.is_empty() {
            by_id.entry(s.session_id.as_str()).or_default().push(i);
        }
    }
    {
        let mut stmt = conn
            .prepare(
                "SELECT session_id, input_tokens, output_tokens, total_cost_usd
                 FROM proxy_request_logs WHERE session_id IS NOT NULL",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(e.to_string()))?;
        while let Some(r) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let sid: String = r.get(0).map_err(|e| AppError::Database(e.to_string()))?;
            let Some(targets) = by_id.get(sid.as_str()) else {
                continue;
            };
            // The same id under two providers is ambiguous: skip it.
            if targets.len() != 1 {
                continue;
            }
            let a = &mut acc[targets[0]];
            a.add(
                r.get(1).unwrap_or(0),
                r.get(2).unwrap_or(0),
                &r.get::<_, String>(3).unwrap_or_default(),
            );
            a.by_id = true;
        }
    }

    // 2. Working directory + time window, for rows without a client id.
    let mut by_dir: HashMap<(&'static str, String), Vec<Window>> = HashMap::new();
    for (i, s) in sessions.iter().enumerate() {
        let (Some(app), Some(dir)) = (proxy_app(&s.provider_id), s.project_dir.as_deref()) else {
            continue;
        };
        let start = secs(s.created_at.or(s.last_active_at));
        let end = secs(s.last_active_at.or(s.created_at));
        if let (Some(start), Some(end)) = (start, end) {
            by_dir.entry((app, normalize_dir(dir))).or_default().push((
                i,
                start - WINDOW_SLACK_SECS,
                end + WINDOW_SLACK_SECS,
            ));
        }
    }
    if !by_dir.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT app_type, client_cwd, created_at, input_tokens, output_tokens, total_cost_usd
                 FROM proxy_request_logs
                 WHERE client_session = 0 AND client_cwd IS NOT NULL",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(e.to_string()))?;
        while let Some(r) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let app: String = r.get(0).map_err(|e| AppError::Database(e.to_string()))?;
            let cwd: String = r.get(1).map_err(|e| AppError::Database(e.to_string()))?;
            let at: i64 = r.get(2).map_err(|e| AppError::Database(e.to_string()))?;
            let Some(app) = proxy_app(&app) else { continue };
            let Some(candidates) = by_dir.get(&(app, normalize_dir(&cwd))) else {
                continue;
            };
            let mut hits = candidates
                .iter()
                .filter(|(_, from, to)| (*from..=*to).contains(&at));
            let (Some((idx, _, _)), None) = (hits.next(), hits.next()) else {
                continue; // none, or ambiguous
            };
            let a = &mut acc[*idx];
            a.add(
                r.get(3).unwrap_or(0),
                r.get(4).unwrap_or(0),
                &r.get::<_, String>(5).unwrap_or_default(),
            );
            a.by_cwd = true;
        }
    }

    Ok(sessions
        .iter()
        .zip(acc)
        .filter(|(_, a)| a.requests > 0)
        .map(|(s, a)| SessionCost {
            provider_id: s.provider_id.clone(),
            session_id: s.session_id.clone(),
            source_path: s.source_path.clone(),
            requests: a.requests,
            input_tokens: a.input,
            output_tokens: a.output,
            total_cost_usd: a.cost.normalize().to_string(),
            matched_by: match (a.by_id, a.by_cwd) {
                (true, true) => CostMatch::Both,
                (true, false) => CostMatch::SessionId,
                _ => CostMatch::WorkingDirectory,
            },
        })
        .collect())
}

/// Logged totals of one client session id (EX-05 `sessions.cost`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTotals {
    pub session_id: String,
    pub requests: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    /// Decimal string (USD).
    pub total_cost_usd: String,
    /// Providers that served the session, first used first.
    pub providers: Vec<String>,
    pub first_ts: Option<i64>,
    pub last_ts: Option<i64>,
}

/// Requests, tokens and cost logged under `session_id` (exact match only).
pub fn totals_for_session_id(db: &Database, session_id: &str) -> Result<SessionTotals, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare(
            "SELECT provider_id, input_tokens, output_tokens, cache_read_tokens,
                    total_cost_usd, created_at
             FROM proxy_request_logs WHERE session_id = ?1 ORDER BY created_at",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut rows = stmt
        .query([session_id])
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut out = SessionTotals {
        session_id: session_id.to_string(),
        ..Default::default()
    };
    let mut cost = Decimal::ZERO;
    while let Some(r) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
        let provider: String = r.get(0).unwrap_or_default();
        let ts: i64 = r.get(5).unwrap_or_default();
        out.requests += 1;
        out.input_tokens += r.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
        out.output_tokens += r.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
        out.cache_read_tokens += r.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
        cost += r
            .get::<_, String>(4)
            .unwrap_or_default()
            .parse::<Decimal>()
            .unwrap_or_default();
        if !provider.is_empty() && !out.providers.contains(&provider) {
            out.providers.push(provider);
        }
        out.first_ts = Some(out.first_ts.map_or(ts, |f| f.min(ts)));
        out.last_ts = Some(out.last_ts.map_or(ts, |l| l.max(ts)));
    }
    out.total_cost_usd = cost.normalize().to_string();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(provider: &str, id: &str, dir: &str, from_ms: i64, to_ms: i64) -> SessionMeta {
        SessionMeta {
            skipped_lines: None,
            provider_id: provider.into(),
            session_id: id.into(),
            title: None,
            summary: None,
            project_dir: Some(dir.into()),
            created_at: Some(from_ms),
            last_active_at: Some(to_ms),
            source_path: Some(format!("/s/{id}.jsonl")),
            resume_command: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn log(
        db: &Database,
        id: &str,
        app: &str,
        session_id: Option<&str>,
        client_session: Option<i64>,
        cwd: Option<&str>,
        at: i64,
        cost: &str,
    ) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd, latency_ms, status_code,
                session_id, created_at, client_session, client_cwd)
             VALUES (?1, 'p', ?2, 'm', 100, 50, ?3, 1, 200, ?4, ?5, ?6, ?7)",
            rusqlite::params![id, app, cost, session_id, at, client_session, cwd],
        )
        .unwrap();
    }

    const T: i64 = 1_800_000_000; // seconds

    #[test]
    fn exact_session_ids_and_unambiguous_windows_are_attributed() {
        let db = Database::memory().unwrap();
        let sessions = vec![
            session("claude", "s-a", "/work/app", T * 1000, (T + 600) * 1000),
            session("claude", "s-b", "/work/other", T * 1000, (T + 600) * 1000),
        ];
        // Exact id (client provided), any data source.
        log(
            &db,
            "r1",
            "claude",
            Some("s-a"),
            Some(1),
            None,
            T + 10,
            "0.10",
        );
        log(&db, "r2", "claude", Some("s-a"), None, None, T + 20, "0.05");
        // Generated id + cwd inside s-b's window.
        log(
            &db,
            "r3",
            "claude",
            Some("gen-1"),
            Some(0),
            Some("/work/other/"),
            T + 30,
            "0.20",
        );
        // Generated id outside every window: unmatched.
        log(
            &db,
            "r4",
            "claude",
            Some("gen-2"),
            Some(0),
            Some("/work/other"),
            T + 9000,
            "9",
        );
        // Unknown id from a client (e.g. deleted session): never cwd-matched.
        log(
            &db,
            "r5",
            "claude",
            Some("gone"),
            Some(1),
            Some("/work/app"),
            T + 40,
            "9",
        );
        // Other app with the same cwd: not this session's traffic.
        log(
            &db,
            "r6",
            "codex",
            Some("gen-3"),
            Some(0),
            Some("/work/app"),
            T + 50,
            "9",
        );

        let costs = session_costs(&db, &sessions).unwrap();
        assert_eq!(costs.len(), 2);
        let a = costs.iter().find(|c| c.session_id == "s-a").unwrap();
        assert_eq!(a.requests, 2);
        assert_eq!(a.total_cost_usd, "0.15");
        assert_eq!(a.input_tokens, 200);
        assert_eq!(a.matched_by, CostMatch::SessionId);
        let b = costs.iter().find(|c| c.session_id == "s-b").unwrap();
        assert_eq!(b.requests, 1);
        assert_eq!(b.total_cost_usd, "0.2");
        assert_eq!(b.matched_by, CostMatch::WorkingDirectory);
    }

    #[test]
    fn overlapping_sessions_in_one_directory_are_not_guessed() {
        let db = Database::memory().unwrap();
        let sessions = vec![
            session("claude", "s-1", "/work/app", T * 1000, (T + 600) * 1000),
            session(
                "claude",
                "s-2",
                "/work/app",
                (T + 300) * 1000,
                (T + 900) * 1000,
            ),
        ];
        // Inside both windows: ambiguous, dropped.
        log(
            &db,
            "r1",
            "claude",
            Some("g1"),
            Some(0),
            Some("/work/app"),
            T + 400,
            "1",
        );
        // Only inside s-2's window.
        log(
            &db,
            "r2",
            "claude",
            Some("g2"),
            Some(0),
            Some("/work/app"),
            T + 800,
            "2",
        );
        let costs = session_costs(&db, &sessions).unwrap();
        assert_eq!(costs.len(), 1);
        assert_eq!(costs[0].session_id, "s-2");
        assert_eq!(costs[0].total_cost_usd, "2");
    }

    #[test]
    fn rows_without_hints_are_never_attributed() {
        let db = Database::memory().unwrap();
        let sessions = vec![session("claude", "s", "/w", T * 1000, (T + 60) * 1000)];
        log(&db, "r1", "claude", None, None, None, T + 1, "1");
        log(&db, "r2", "claude", Some("x"), None, Some("/w"), T + 1, "1");
        assert!(session_costs(&db, &sessions).unwrap().is_empty());
    }
}

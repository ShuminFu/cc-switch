//! Claude Code status line (OB-03).
//!
//! `cc-switch-cli statusline` is Claude Code's `statusLine` command: Claude
//! Code pipes a JSON object (`session_id`, `workspace.current_dir`,
//! `cost.total_cost_usd`, …) on stdin after each turn and shows the first
//! line we print. We print the provider serving the session, the session's
//! cost, today's spend and the nearest budget (the covering budget with the
//! highest percentage, OB-01).
//!
//! It must be fast (< 50 ms with the app closed, `benches/usage_queries.rs`),
//! so it never initialises the app: it opens the database **read-only**
//! without migrations, reads the device settings for the current provider,
//! and runs a handful of indexed queries. Any failure degrades to a shorter
//! line; the command always exits 0 so Claude Code keeps its prompt.
//!
//! Installing writes `statusLine` into `~/.claude/settings.json` through the
//! live-config overlay (ADR-0015), so provider switches and proxy takeover
//! keep it, and removing it restores the user's previous `statusLine`.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, TimeZone};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;
use crate::services::live_overlay::{self, StatusLineState};
use crate::services::usage_controls::budget::{self, Budget, RequestScope, SpendScope};

/// Arguments appended to the CLI path to form the status-line command.
pub const STATUSLINE_ARG: &str = "statusline";

/// The parts of Claude Code's status-line JSON we use.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct StatusInput {
    pub session_id: Option<String>,
    /// Claude Code's own cost estimate for the session.
    pub claude_cost_usd: Option<f64>,
}

impl StatusInput {
    pub fn parse(raw: &str) -> Self {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            return Self::default();
        };
        Self {
            session_id: v
                .get("session_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            claude_cost_usd: v
                .get("cost")
                .and_then(|c| c.get("total_cost_usd"))
                .and_then(Value::as_f64),
        }
    }
}

/// What the status line shows.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct StatusLine {
    pub provider: Option<String>,
    /// From the request log, or Claude Code's estimate when the session has
    /// no logged requests (direct connection without the proxy).
    pub session_cost_usd: Option<f64>,
    pub session_cost_estimated: bool,
    pub today_usd: Option<f64>,
    /// (name, percent, spent, amount)
    pub budget: Option<(String, f64, f64, f64)>,
}

impl StatusLine {
    pub fn render(&self) -> String {
        let mut parts = vec![self
            .provider
            .clone()
            .unwrap_or_else(|| "CC Switch".to_string())];
        if let Some(cost) = self.session_cost_usd {
            let mark = if self.session_cost_estimated { "~" } else { "" };
            parts.push(format!("session {mark}${cost:.2}"));
        }
        if let Some(today) = self.today_usd {
            parts.push(format!("today ${today:.2}"));
        }
        if let Some((name, percent, spent, amount)) = &self.budget {
            parts.push(format!("{name} {percent:.0}% (${spent:.2}/${amount:.2})"));
        }
        parts.join(" · ")
    }
}

/// The database the app uses: the folder named in the running app's
/// discovery file (data-dir override) or the default config dir. The
/// discovery file is read directly; its token is never resolved.
pub fn database_path() -> PathBuf {
    let discovery = crate::local_api::discovery_path();
    if let Some(dir) = std::fs::read_to_string(&discovery)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("dataDir").and_then(Value::as_str).map(PathBuf::from))
    {
        let path = dir.join("cc-switch.db");
        if path.is_file() && !crate::portable::is_portable() {
            return path;
        }
    }
    crate::config::get_app_config_dir().join("cc-switch.db")
}

/// Open the database read-only (no migrations, short busy timeout).
pub fn open_read_only(path: &Path) -> Result<Connection, AppError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(200));
    Ok(conn)
}

fn provider_name(conn: &Connection, id: &str) -> Option<String> {
    conn.query_row(
        "SELECT name FROM providers WHERE id = ?1 AND app_type = 'claude'",
        [id],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
}

/// The provider that served the session's last request, else the current
/// Claude provider (device settings, then the database flag).
fn session_provider(
    conn: &Connection,
    session: Option<&str>,
    current: Option<String>,
) -> Option<String> {
    let last = session.and_then(|s| {
        conn.query_row(
            "SELECT provider_id FROM proxy_request_logs WHERE session_id = ?1
              ORDER BY created_at DESC LIMIT 1",
            [s],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    });
    let current = current.or_else(|| {
        conn.query_row(
            "SELECT id FROM providers WHERE app_type = 'claude' AND is_current = 1 LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    });
    last.or(current)
}

fn session_cost(conn: &Connection, session: &str) -> Option<f64> {
    conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(CAST(total_cost_usd AS REAL)), 0)
           FROM proxy_request_logs WHERE session_id = ?1",
        [session],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
    )
    .ok()
    .and_then(|(n, cost)| (n > 0).then_some(cost))
}

fn budgets(conn: &Connection) -> Vec<Budget> {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        [budget::BUDGETS_KEY],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|raw| serde_json::from_str(&raw).ok())
    .unwrap_or_default()
}

/// Compute the status line for `input` from an open connection.
/// `current_provider` is the device setting (`None` = use the database).
pub fn compute<Tz: TimeZone>(
    conn: &Connection,
    input: &StatusInput,
    current_provider: Option<String>,
    now: &DateTime<Tz>,
) -> StatusLine {
    let session = input.session_id.as_deref();
    let provider_id = session_provider(conn, session, current_provider);
    let mut line = StatusLine {
        provider: provider_id
            .as_deref()
            .map(|id| provider_name(conn, id).unwrap_or_else(|| id.to_string())),
        ..StatusLine::default()
    };
    match session.and_then(|s| session_cost(conn, s)) {
        Some(cost) => line.session_cost_usd = Some(cost),
        None => {
            line.session_cost_usd = input.claude_cost_usd;
            line.session_cost_estimated = input.claude_cost_usd.is_some();
        }
    }
    let day = budget::window(budget::BudgetPeriod::Daily, None, None, now);
    line.today_usd = budget::spend_between_on_conn(
        conn,
        SpendScope::default(),
        day.start_ts,
        day.end_ts,
        day.first_day,
        day.day_after_last,
    )
    .ok();
    let project = crate::services::usage_controls::projects::active_project_on_conn(conn, "claude");
    let req = RequestScope {
        app: "claude",
        provider_id: provider_id.as_deref(),
        session_id: session,
        project_id: project.as_deref(),
    };
    if let Some(top) = budget::statuses_for_request(conn, &budgets(conn), &req, now)
        .ok()
        .and_then(|list| list.into_iter().next())
    {
        line.budget = Some((
            top.budget.name.clone(),
            top.percent,
            top.spent_usd,
            top.budget.amount_usd,
        ));
    }
    line
}

/// `cc-switch-cli statusline`: the line for Claude Code's JSON on stdin.
pub fn run(stdin_json: &str) -> String {
    let input = StatusInput::parse(stdin_json);
    let path = database_path();
    if !path.is_file() {
        return StatusLine::default().render();
    }
    match open_read_only(&path) {
        Ok(conn) => {
            let current =
                crate::settings::get_current_provider(&crate::app_config::AppType::Claude);
            compute(&conn, &input, current, &Local::now()).render()
        }
        Err(_) => StatusLine::default().render(),
    }
}

// ---------------------------------------------------------------------------
// Install / remove (through the live overlay)
// ---------------------------------------------------------------------------

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeStatusLineInfo {
    pub installed: bool,
    /// The installed command, or the one that would be installed.
    pub command: String,
}

/// Quote `path` for a POSIX shell / cmd.exe when it contains spaces.
fn quote(path: &str) -> String {
    if !path.contains([' ', '\'', '"']) {
        return path.to_string();
    }
    if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// The status-line command for the CLI at `cli` (a path or `cc-switch-cli`).
pub fn command_for(cli: &str) -> String {
    format!("{} {STATUSLINE_ARG}", quote(cli))
}

/// The CLI next to the running executable, else `cc-switch-cli` on `PATH`.
pub fn default_command() -> String {
    let name = if cfg!(windows) {
        "cc-switch-cli.exe"
    } else {
        "cc-switch-cli"
    };
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(name)))
        .filter(|p| p.is_file());
    match beside {
        Some(path) => command_for(&path.to_string_lossy()),
        None => command_for(crate::cli::BIN),
    }
}

pub fn info() -> ClaudeStatusLineInfo {
    match live_overlay::load().claude_status_line {
        Some(line) => ClaudeStatusLineInfo {
            installed: true,
            command: line.command,
        },
        None => ClaudeStatusLineInfo {
            installed: false,
            command: default_command(),
        },
    }
}

/// The user's own `statusLine` in the live settings (if any).
fn live_status_line() -> Option<Value> {
    let path = crate::config::get_claude_settings_path();
    if !crate::config::overlay_exists(&path) {
        return None;
    }
    crate::config::read_json_file::<Value>(&path)
        .ok()?
        .get("statusLine")
        .cloned()
}

/// Install `command` as Claude Code's status line (keeps the user's own
/// `statusLine` to restore on removal).
pub fn install(command: &str) -> Result<ClaudeStatusLineInfo, AppError> {
    let command = command.trim();
    if command.is_empty() {
        return Err(AppError::InvalidInput(
            "status-line command is empty".into(),
        ));
    }
    live_overlay::update(|state| {
        let previous = match &state.claude_status_line {
            Some(old) => old.previous.clone(),
            None => live_status_line(),
        };
        state.claude_status_line = Some(StatusLineState {
            command: command.to_string(),
            previous,
        });
        Ok(())
    })?;
    Ok(info())
}

/// Remove the status line, restoring the user's previous one.
pub fn uninstall() -> Result<ClaudeStatusLineInfo, AppError> {
    live_overlay::update(|state| {
        state.claude_status_line = None;
        Ok(())
    })?;
    Ok(info())
}

#[cfg(test)]
#[path = "statusline_tests.rs"]
mod tests;

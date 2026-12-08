//! Characterization tests for the usage query layer.
//!
//! One fixture (detail rows across apps, providers, models and statuses; session rows that
//! do or do not duplicate a proxy row; hand-written daily rollups) is read through every
//! query path over an app x provider x model x range matrix. Each cell is compared with an
//! independent oracle, and the query functions are compared with each other, so a slip in
//! one of the hand-built WHERE clauses or positional parameter lists shows up as a wrong
//! total instead of a silently wrong dashboard.

use super::*;
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_FRESH;
use chrono::{Days, LocalResult};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashSet};

const SONNET: &str = "claude-sonnet-4-6";
const OPUS: &str = "claude-opus-4-7";
const HAIKU: &str = "claude-haiku-4-5";
const GPT: &str = "gpt-5.5";
const GEMINI: &str = "gemini-2.5-pro";
const FLASH: &str = "gemini-2.5-flash";

const ALPHA: &str = "Alpha Relay";
const BETA: &str = "Beta Gateway";
const CLAUDE_SESSION: &str = "Claude (Session)";

/// Rows of the `providers` table: `(id, app_type, name)`.
const PROVIDERS: &[(&str, &str, &str)] = &[
    ("prov-a", "claude", ALPHA),
    ("prov-a", "claude-desktop", ALPHA),
    ("prov-a", "codex", ALPHA),
    ("prov-b", "claude", BETA),
    ("prov-b", "codex", BETA),
    ("prov-b", "gemini", BETA),
];

/// `(request_id, app_type, provider_id, model, pricing_model, data_source,
///   (days_ago, hour, minute), [input, output, cache_read, cache_creation], status, cost,
///   counted)`.
///
/// `counted == false` marks a session row that duplicates a 2xx proxy row of the same app
/// within the dedup window; every read path must hide it. Each row's timestamp is offset by
/// its index in seconds so `created_at` is unique and the request-log order is total.
type RowSpec = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    (u64, u32, u32),
    [i64; 4],
    i64,
    &'static str,
    bool,
);

#[rustfmt::skip]
const ROWS: &[RowSpec] = &[
    ("c01", "claude", "prov-a", SONNET, None, "proxy", (0, 10, 0), [1200, 300, 500, 40], 200, "0.0123", true),
    // Same usage as c01 a second later; the model differs only in case.
    ("c02", "claude", "_session", "Claude-Sonnet-4-6", None, "session_log", (0, 10, 0), [1200, 300, 500, 40], 200, "0.0123", false),
    ("c03", "claude", "prov-a", SONNET, Some(""), "proxy", (0, 14, 0), [800, 200, 0, 0], 200, "0.0071", true),
    ("c04", "claude", "prov-a", "sonnet-alias", Some(SONNET), "proxy", (0, 20, 0), [600, 150, 100, 0], 200, "0.0055", true),
    ("c05", "claude", "prov-b", OPUS, None, "proxy", (0, 14, 0), [2000, 500, 0, 300], 200, "0.0950", true),
    ("c06", "claude", "prov-b", OPUS, None, "proxy", (0, 20, 0), [100, 0, 0, 0], 429, "0.0001", true),
    ("c07", "claude", "prov-a", SONNET, Some(OPUS), "proxy", (1, 10, 0), [900, 250, 300, 0], 200, "0.0412", true),
    ("c08", "claude", "prov-a", SONNET, None, "proxy", (1, 14, 0), [400, 80, 0, 0], 500, "0.0020", true),
    // Same usage as c08, but only a 2xx proxy row hides a session row.
    ("c09", "claude", "_session", SONNET, None, "session_log", (1, 14, 0), [400, 80, 0, 0], 200, "0.0020", true),
    ("c10", "claude", "_session", SONNET, None, "session_log", (1, 20, 0), [1500, 350, 700, 60], 200, "0.0188", true),
    ("c11", "claude", "prov-b", SONNET, None, "proxy", (1, 20, 0), [700, 120, 0, 0], 200, "0.0060", true),
    // Same usage as c05, three days apart.
    ("c12", "claude", "_session", OPUS, None, "session_log", (3, 10, 0), [2000, 500, 0, 300], 200, "0.0950", true),
    ("c13", "claude", "prov-a", SONNET, None, "proxy", (3, 10, 0), [300, 90, 50, 0], 429, "0.0009", true),
    ("c14", "claude", "prov-b", OPUS, None, "proxy", (3, 14, 0), [1100, 260, 400, 20], 200, "0.0730", true),
    ("c15", "claude", "prov-a", "unknown", None, "proxy", (3, 20, 0), [500, 100, 0, 0], 200, "0.0045", true),
    // A proxy row whose model is 'unknown' matches a session row of any model.
    ("c16", "claude", "_session", SONNET, None, "session_log", (3, 20, 0), [500, 100, 0, 0], 200, "0.0045", false),
    // Detail row on a day that also has rollups.
    ("c17", "claude", "prov-a", SONNET, None, "proxy", (41, 11, 0), [650, 130, 0, 0], 200, "0.0050", true),
    ("c18", "claude", "prov-b", SONNET, None, "proxy", (0, 10, 20), [350, 70, 0, 0], 200, "0.0031", true),
    ("c19", "claude", "prov-a", OPUS, None, "proxy", (0, 20, 40), [1250, 310, 200, 0], 200, "0.0620", true),
    ("c20", "claude", "prov-b", SONNET, None, "proxy", (1, 10, 0), [880, 170, 60, 0], 200, "0.0077", true),
    // Same usage as c20 twelve minutes later: outside the 600 s dedup window.
    ("c21", "claude", "_session", SONNET, None, "session_log", (1, 10, 12), [880, 170, 60, 0], 200, "0.0077", true),
    ("c22", "claude", "_session", HAIKU, None, "session_log", (3, 14, 0), [250, 40, 0, 0], 200, "0.0006", true),
    ("c23", "claude", "prov-a", HAIKU, None, "proxy", (1, 20, 0), [260, 45, 0, 0], 200, "0.0007", true),
    ("c24", "claude", "prov-b", SONNET, None, "proxy", (0, 14, 0), [5000, 800, 2000, 100], 200, "0.1100", true),
    ("c25", "claude", "prov-a", SONNET, None, "proxy", (1, 14, 0), [720, 140, 0, 0], 429, "0.0004", true),
    ("c26", "claude", "prov-a", SONNET, None, "proxy", (0, 14, 45), [180, 30, 0, 0], 200, "0.0010", true),
    ("d01", "claude-desktop", "prov-a", SONNET, None, "proxy", (0, 10, 0), [1000, 220, 0, 0], 200, "0.0090", true),
    ("d02", "claude-desktop", "desk-only", OPUS, None, "proxy", (1, 14, 0), [300, 60, 0, 0], 200, "0.0150", true),
    ("d03", "claude-desktop", "prov-a", SONNET, None, "proxy", (3, 14, 0), [450, 90, 0, 0], 500, "0.0030", true),
    // Same usage as d01, but the dedup compares the raw (unfolded) app_type.
    ("d04", "claude", "_session", SONNET, None, "session_log", (0, 10, 0), [1000, 220, 0, 0], 200, "0.0090", true),
    ("d05", "claude-desktop", "prov-a", "sonnet-alias", Some(SONNET), "proxy", (1, 10, 0), [520, 100, 0, 0], 200, "0.0046", true),
    ("d06", "claude-desktop", "prov-a", OPUS, None, "proxy", (0, 20, 0), [880, 210, 0, 0], 200, "0.0410", true),
    ("x01", "codex", "prov-a", GPT, None, "proxy", (0, 10, 0), [3000, 600, 1200, 0], 200, "0.0210", true),
    ("x02", "codex", "prov-b", GPT, None, "proxy", (0, 14, 0), [2000, 400, 800, 25], 200, "0.0180", true),
    // Codex sessions report no cache writes, so 0 matches any proxy cache_creation value.
    ("x03", "codex", "_codex_session", GPT, None, "codex_session", (0, 14, 0), [2000, 400, 800, 0], 200, "0.0180", false),
    ("x04", "codex", "prov-a", SONNET, None, "proxy", (0, 20, 0), [700, 140, 0, 0], 200, "0.0064", true),
    ("x05", "codex", "prov-b", "gpt-alias", Some(GPT), "proxy", (1, 10, 0), [1500, 300, 500, 0], 200, "0.0105", true),
    ("x06", "codex", "prov-b", GPT, None, "proxy", (1, 14, 0), [800, 0, 0, 0], 429, "0.0008", true),
    ("x07", "codex", "_codex_session", GPT, None, "codex_session", (1, 20, 0), [2500, 500, 1000, 0], 200, "0.0175", true),
    ("x08", "codex", "prov-a", GPT, None, "proxy", (3, 10, 0), [1800, 350, 600, 0], 500, "0.0012", true),
    ("x09", "codex", "_codex_session", GPT, None, "codex_session", (3, 10, 0), [1800, 350, 600, 0], 200, "0.0126", true),
    ("x10", "codex", "prov-a", "gpt-alias", Some(""), "proxy", (3, 14, 0), [900, 180, 0, 0], 200, "0.0070", true),
    ("x11", "codex", "prov-b", SONNET, Some(SONNET), "proxy", (3, 20, 0), [400, 70, 100, 0], 200, "0.0038", true),
    ("x12", "codex", "prov-a", GPT, None, "proxy", (1, 20, 30), [2600, 520, 900, 0], 200, "0.0190", true),
    ("x13", "codex", "prov-b", GPT, None, "proxy", (0, 20, 0), [1200, 260, 400, 0], 500, "0.0016", true),
    ("x14", "codex", "_codex_session", "gpt-5.5-codex", None, "codex_session", (0, 20, 0), [1900, 380, 0, 0], 200, "0.0133", true),
    ("x15", "codex", "prov-a", GPT, Some(GPT), "proxy", (3, 20, 0), [1000, 200, 300, 0], 200, "0.0072", true),
    ("x16", "codex", "prov-b", SONNET, None, "proxy", (1, 14, 0), [430, 85, 0, 0], 200, "0.0039", true),
    ("g01", "gemini", "prov-b", GEMINI, None, "proxy", (0, 10, 0), [2200, 330, 900, 0], 200, "0.0140", true),
    ("g02", "gemini", "_gemini_session", GEMINI, None, "gemini_session", (0, 10, 0), [2200, 330, 900, 0], 200, "0.0140", false),
    ("g03", "gemini", "prov-b", GEMINI, None, "proxy", (1, 14, 0), [1000, 200, 0, 0], 429, "0.0011", true),
    ("g04", "gemini", "_gemini_session", GEMINI, None, "gemini_session", (1, 20, 0), [1300, 260, 100, 0], 200, "0.0090", true),
    ("g05", "gemini", "gem-direct", GEMINI, None, "proxy", (3, 14, 0), [600, 120, 0, 0], 200, "0.0042", true),
    ("g06", "gemini", "prov-b", SONNET, None, "proxy", (3, 20, 0), [300, 50, 0, 0], 500, "0.0015", true),
    ("g07", "gemini", "prov-b", GEMINI, Some(FLASH), "proxy", (0, 14, 0), [3000, 450, 1200, 0], 200, "0.0035", true),
    ("g08", "gemini", "prov-b", FLASH, None, "proxy", (1, 10, 0), [1700, 300, 0, 0], 200, "0.0021", true),
    ("g09", "gemini", "_gemini_session", GEMINI, None, "gemini_session", (3, 10, 0), [800, 160, 0, 0], 200, "0.0057", true),
    ("g10", "gemini", "prov-b", GEMINI, None, "proxy", (0, 20, 0), [900, 180, 0, 0], 429, "0.0002", true),
    ("g11", "gemini", "prov-b", GEMINI, None, "proxy", (3, 14, 0), [1100, 210, 350, 0], 200, "0.0081", true),
    ("o01", "opencode", "_opencode_session", "kimi-k2", None, "opencode_session", (1, 10, 0), [400, 90, 0, 0], 200, "0.0018", true),
];

/// `(days_ago, app_type, provider_id, model, pricing_model, [request_count, success_count],
///   [input, output, cache_read, cache_creation], cost)`.
type RollupSpec = (
    u64,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    [i64; 2],
    [i64; 4],
    &'static str,
);

#[rustfmt::skip]
const ROLLUPS: &[RollupSpec] = &[
    (40, "claude", "prov-a", SONNET, "", [12, 11], [9000, 2100, 3000, 400], "0.4100"),
    (40, "codex", "prov-b", GPT, "", [8, 8], [15000, 3000, 6000, 0], "0.1500"),
    (41, "claude-desktop", "prov-a", SONNET, "", [5, 5], [4000, 900, 0, 0], "0.0700"),
    (41, "claude", "_session", SONNET, "", [6, 6], [5200, 1200, 1800, 120], "0.0950"),
    (42, "codex", "prov-a", "sonnet-alias", SONNET, [3, 2], [2100, 400, 0, 0], "0.0330"),
    (42, "gemini", "prov-b", GEMINI, "", [9, 7], [12000, 1800, 4000, 0], "0.0720"),
    (43, "claude", "prov-b", OPUS, "", [4, 4], [6000, 1500, 1000, 500], "0.5200"),
    (45, "claude", "prov-a", SONNET, OPUS, [2, 1], [1500, 300, 0, 0], "0.0600"),
    (45, "codex", "_codex_session", GPT, "", [7, 7], [9800, 1900, 4000, 0], "0.0910"),
];

struct FixtureRow {
    request_id: &'static str,
    app_type: &'static str,
    provider_id: &'static str,
    model: &'static str,
    pricing_model: Option<&'static str>,
    data_source: &'static str,
    created_at: i64,
    tokens: [i64; 4],
    status: i64,
    cost: &'static str,
    counted: bool,
}

struct FixtureRollup {
    date: String,
    app_type: &'static str,
    provider_id: &'static str,
    model: &'static str,
    pricing_model: &'static str,
    requests: i64,
    success: i64,
    tokens: [i64; 4],
    cost: &'static str,
}

struct Fixture {
    db: Database,
    today: NaiveDate,
    rows: Vec<FixtureRow>,
    rollups: Vec<FixtureRollup>,
}

impl Fixture {
    fn new() -> Result<Self, AppError> {
        let today = Local::now().date_naive();
        let rows: Vec<FixtureRow> = ROWS
            .iter()
            .enumerate()
            .map(|(idx, spec)| {
                let (request_id, app_type, provider_id, model, pricing_model, data_source) =
                    (spec.0, spec.1, spec.2, spec.3, spec.4, spec.5);
                let (days_ago, hour, minute) = spec.6;
                FixtureRow {
                    request_id,
                    app_type,
                    provider_id,
                    model,
                    pricing_model,
                    data_source,
                    created_at: ts(today, days_ago, hour, minute) + idx as i64,
                    tokens: spec.7,
                    status: spec.8,
                    cost: spec.9,
                    counted: spec.10,
                }
            })
            .collect();
        let rollups: Vec<FixtureRollup> = ROLLUPS
            .iter()
            .map(|spec| FixtureRollup {
                date: day(today, spec.0).format("%Y-%m-%d").to_string(),
                app_type: spec.1,
                provider_id: spec.2,
                model: spec.3,
                pricing_model: spec.4,
                requests: spec.5[0],
                success: spec.5[1],
                tokens: spec.6,
                cost: spec.7,
            })
            .collect();

        // get_request_logs / get_request_detail rewrite zero-cost rows in place; non-zero
        // costs with at most 4 decimals keep every read side-effect free and every 6-dp
        // formatted (sub)total exact.
        for cost in rows
            .iter()
            .map(|r| r.cost)
            .chain(rollups.iter().map(|r| r.cost))
        {
            let value = dec(cost);
            assert!(
                value > Decimal::ZERO,
                "fixture cost {cost} must be non-zero"
            );
            assert!(
                value.scale() <= 4,
                "fixture cost {cost} has more than 4 decimals"
            );
        }
        let unique: HashSet<i64> = rows.iter().map(|r| r.created_at).collect();
        assert_eq!(unique.len(), rows.len(), "created_at must be unique");

        let db = Database::memory()?;
        {
            let conn = lock_conn!(db.conn);
            for (id, app_type, name) in PROVIDERS {
                conn.execute(
                    "INSERT INTO providers (id, app_type, name, settings_config)
                     VALUES (?1, ?2, ?3, '{}')",
                    params![id, app_type, name],
                )?;
            }
            for row in &rows {
                insert_row(&conn, row)?;
            }
            for rollup in &rollups {
                insert_rollup(&conn, rollup)?;
            }
        }

        Ok(Self {
            db,
            today,
            rows,
            rollups,
        })
    }

    fn row(&self, request_id: &str) -> &FixtureRow {
        self.rows
            .iter()
            .find(|r| r.request_id == request_id)
            .expect("fixture row")
    }

    /// The five ranges of the matrix. Every range is explicit because get_daily_trends
    /// falls back to the last 24 h when no range is given.
    fn windows(&self) -> Vec<Window> {
        let today = self.today;
        let anchor = ts(today, 0, 16, 0);
        vec![
            // Hourly trend branch; the rollup bounds are empty.
            Window {
                label: "last 24 h",
                start: anchor - 24 * 60 * 60,
                end: anchor,
            },
            Window {
                label: "3 days through today",
                start: ts(today, 3, 0, 0),
                end: ts(today, 0, 23, 59),
            },
            Window {
                label: "60 days incl. rollups",
                start: ts(today, 60, 0, 0),
                end: ts(today, 0, 23, 59),
            },
            // The first (day 42) and last (yesterday) days are partial: their rollups are
            // left out, while the full days 41 and 40 are counted.
            Window {
                label: "starts mid-day on a rollup day",
                start: ts(today, 42, 12, 0),
                end: ts(today, 1, 12, 0),
            },
            // Rollup bounds are empty (start day > end day): the `1 = 0` branch.
            Window {
                label: "2 h inside a rollup day",
                start: ts(today, 41, 10, 0),
                end: ts(today, 41, 12, 0),
            },
        ]
    }
}

fn insert_row(conn: &Connection, row: &FixtureRow) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model, pricing_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_token_semantics,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
            total_cost_usd, latency_ms, status_code, created_at, data_source
        ) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?9, ?10, '0', '0', '0', '0', ?11, 100, ?12,
                  ?13, ?14)",
        params![
            row.request_id,
            row.provider_id,
            row.app_type,
            row.model,
            row.pricing_model,
            row.tokens[0],
            row.tokens[1],
            row.tokens[2],
            row.tokens[3],
            INPUT_TOKEN_SEMANTICS_FRESH,
            row.cost,
            row.status,
            row.created_at,
            row.data_source,
        ],
    )?;
    Ok(())
}

fn insert_rollup(conn: &Connection, rollup: &FixtureRollup) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO usage_daily_rollups (
            date, app_type, provider_id, model, request_model, pricing_model,
            request_count, success_count, input_tokens, output_tokens,
            cache_read_tokens, cache_creation_tokens, input_token_semantics,
            total_cost_usd, avg_latency_ms
        ) VALUES (?1, ?2, ?3, ?4, '', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 100)",
        params![
            rollup.date,
            rollup.app_type,
            rollup.provider_id,
            rollup.model,
            rollup.pricing_model,
            rollup.requests,
            rollup.success,
            rollup.tokens[0],
            rollup.tokens[1],
            rollup.tokens[2],
            rollup.tokens[3],
            INPUT_TOKEN_SEMANTICS_FRESH,
            rollup.cost,
        ],
    )?;
    Ok(())
}

fn day(today: NaiveDate, days_ago: u64) -> NaiveDate {
    today
        .checked_sub_days(Days::new(days_ago))
        .expect("fixture date in range")
}

/// Local timestamp of `hour:minute` on the day `days_ago` days before `today`.
fn ts(today: NaiveDate, days_ago: u64, hour: u32, minute: u32) -> i64 {
    let naive = day(today, days_ago)
        .and_hms_opt(hour, minute, 0)
        .expect("valid wall-clock time");
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt.timestamp(),
        LocalResult::Ambiguous(earliest, _) => earliest.timestamp(),
        // Only a midnight bound can fall into a DST gap; use the first valid hour.
        LocalResult::None => Local
            .from_local_datetime(&(naive + chrono::Duration::hours(1)))
            .earliest()
            .expect("valid local time after a DST gap")
            .timestamp(),
    }
}

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).expect("decimal cost")
}

/// Recovers the success count from a percentage computed as `success / total * 100`.
fn success_count(rate: f32, requests: u64) -> u64 {
    (f64::from(rate) * requests as f64 / 100.0).round() as u64
}

fn fold_app(app_type: &str) -> &str {
    if app_type == "claude-desktop" {
        "claude"
    } else {
        app_type
    }
}

/// Mirrors `provider_name_coalesce`: providers are joined on (id, raw app_type).
fn display_name(provider_id: &str, app_type: &str) -> String {
    if let Some((_, _, name)) = PROVIDERS
        .iter()
        .find(|(id, app, _)| *id == provider_id && *app == app_type)
    {
        return (*name).to_string();
    }
    match provider_id {
        "_session" => CLAUDE_SESSION,
        "_codex_session" => "Codex (Session)",
        "_gemini_session" => "Gemini (Session)",
        "_opencode_session" => "OpenCode (Session)",
        other => other,
    }
    .to_string()
}

fn effective_model<'a>(model: &'a str, pricing_model: Option<&'a str>) -> &'a str {
    pricing_model.filter(|m| !m.is_empty()).unwrap_or(model)
}

fn in_rollup_bounds(bounds: &RollupDateBounds, date: &str) -> bool {
    !bounds.is_empty
        && bounds.start.as_deref().is_none_or(|start| date >= start)
        && bounds.end.as_deref().is_none_or(|end| date <= end)
}

#[derive(Debug, Clone, Copy)]
struct Window {
    label: &'static str,
    start: i64,
    end: i64,
}

#[derive(Debug, Clone, Copy)]
struct Scope {
    app: Option<&'static str>,
    provider: Option<&'static str>,
    model: Option<&'static str>,
    window: Window,
}

impl Scope {
    fn label(&self) -> String {
        format!(
            "app={:?} provider={:?} model={:?} range={:?}",
            self.app, self.provider, self.model, self.window.label
        )
    }

    fn selects(&self, app_type: &str, provider_name: &str, model: &str) -> bool {
        self.app.is_none_or(|app| fold_app(app_type) == app)
            && self.provider.is_none_or(|p| provider_name == p)
            && self.model.is_none_or(|m| model == m)
    }

    fn log_filters(&self, status_code: Option<u16>) -> LogFilters {
        LogFilters {
            app_type: self.app.map(str::to_string),
            provider_name: self.provider.map(str::to_string),
            model: self.model.map(str::to_string),
            status_code,
            status_class: None,
            search: None,
            start_date: Some(self.window.start),
            end_date: Some(self.window.end),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Totals {
    requests: u64,
    success: u64,
    input: u64,
    output: u64,
    cache_read: u64,
    cache_creation: u64,
    cost: Decimal,
}

impl Totals {
    fn add(&mut self, other: &Totals) {
        self.requests += other.requests;
        self.success += other.success;
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_creation += other.cache_creation;
        self.cost += other.cost;
    }

    fn from_parts(requests: i64, success: i64, tokens: [i64; 4], cost: &str) -> Self {
        Self {
            requests: requests as u64,
            success: success as u64,
            input: tokens[0] as u64,
            output: tokens[1] as u64,
            cache_read: tokens[2] as u64,
            cache_creation: tokens[3] as u64,
            cost: dec(cost),
        }
    }

    fn from_summary(summary: &UsageSummary) -> Self {
        Self {
            requests: summary.total_requests,
            success: success_count(summary.success_rate, summary.total_requests),
            input: summary.total_input_tokens,
            output: summary.total_output_tokens,
            cache_read: summary.total_cache_read_tokens,
            cache_creation: summary.total_cache_creation_tokens,
            cost: dec(&summary.total_cost),
        }
    }

    /// The fields every grouped query reports: requests, fresh input + output, cost.
    fn group(&self) -> Group {
        Group {
            requests: self.requests,
            tokens: self.input + self.output,
            cost: self.cost,
        }
    }

    fn rounded(mut self) -> Self {
        self.cost = self.cost.round_dp(6);
        self
    }

    fn without_success(mut self) -> Self {
        self.success = 0;
        self
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Group {
    requests: u64,
    tokens: u64,
    cost: Decimal,
}

impl Group {
    fn add(&mut self, requests: u64, tokens: u64, cost: Decimal) {
        self.requests += requests;
        self.tokens += tokens;
        self.cost += cost;
    }

    fn rounded(mut self) -> Self {
        self.cost = self.cost.round_dp(6);
        self
    }
}

/// One fixture row or rollup selected by a scope, keyed the way the grouped queries key it.
struct Hit {
    provider_id: &'static str,
    provider_name: String,
    app: &'static str,
    model: &'static str,
    totals: Totals,
}

/// Oracle: the detail rows and rollups a scope must count.
fn hits(fx: &Fixture, scope: &Scope) -> Vec<Hit> {
    let mut hits = Vec::new();
    for row in &fx.rows {
        let in_range = row.created_at >= scope.window.start && row.created_at <= scope.window.end;
        let name = display_name(row.provider_id, row.app_type);
        let model = effective_model(row.model, row.pricing_model);
        if row.counted && in_range && scope.selects(row.app_type, &name, model) {
            let success = i64::from((200..300).contains(&row.status));
            hits.push(Hit {
                provider_id: row.provider_id,
                provider_name: name,
                app: fold_app(row.app_type),
                model,
                totals: Totals::from_parts(1, success, row.tokens, row.cost),
            });
        }
    }

    let bounds = compute_rollup_date_bounds(Some(scope.window.start), Some(scope.window.end))
        .expect("rollup bounds");
    for rollup in &fx.rollups {
        let name = display_name(rollup.provider_id, rollup.app_type);
        let model = effective_model(rollup.model, Some(rollup.pricing_model));
        if in_rollup_bounds(&bounds, &rollup.date) && scope.selects(rollup.app_type, &name, model) {
            hits.push(Hit {
                provider_id: rollup.provider_id,
                provider_name: name,
                app: fold_app(rollup.app_type),
                model,
                totals: Totals::from_parts(
                    rollup.requests,
                    rollup.success,
                    rollup.tokens,
                    rollup.cost,
                ),
            });
        }
    }
    hits
}

fn expected_totals(hits: &[Hit]) -> Totals {
    let mut totals = Totals::default();
    for hit in hits {
        totals.add(&hit.totals);
    }
    totals
}

/// Oracle for get_request_logs: counted detail rows only, newest first.
fn expected_log_ids(fx: &Fixture, scope: &Scope, status: Option<u16>) -> Vec<&'static str> {
    expected_log_ids_where(fx, scope, |row| {
        status.is_none_or(|s| row.status == i64::from(s))
    })
}

/// [`expected_log_ids`] with an arbitrary log-only filter in place of the status code.
fn expected_log_ids_where(
    fx: &Fixture,
    scope: &Scope,
    keep: impl Fn(&FixtureRow) -> bool,
) -> Vec<&'static str> {
    let mut rows: Vec<&FixtureRow> = fx
        .rows
        .iter()
        .filter(|row| {
            row.counted
                && row.created_at >= scope.window.start
                && row.created_at <= scope.window.end
                && keep(row)
                && scope.selects(
                    row.app_type,
                    &display_name(row.provider_id, row.app_type),
                    effective_model(row.model, row.pricing_model),
                )
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.created_at));
    rows.iter().map(|row| row.request_id).collect()
}

/// The 3 x 3 x 2 x 5 matrix of the ticket: 90 cells.
fn matrix(fx: &Fixture) -> Vec<Scope> {
    let mut cells = Vec::new();
    for window in fx.windows() {
        for app in [None, Some("claude"), Some("codex")] {
            for provider in [None, Some(ALPHA), Some(CLAUDE_SESSION)] {
                for model in [None, Some(SONNET)] {
                    cells.push(Scope {
                        app,
                        provider,
                        model,
                        window,
                    });
                }
            }
        }
    }
    cells
}

/// Fetches every page of `filters` and checks the paging metadata on the way.
fn collect_log_pages(
    db: &Database,
    filters: &LogFilters,
    page_size: u32,
    cell: &str,
) -> Result<(u32, Vec<RequestLogDetail>), AppError> {
    let mut rows = Vec::new();
    let mut total = None;
    let max_page = (ROWS.len() as u32).div_ceil(page_size) + 1;
    for page in 0..=max_page {
        let logs = db.get_request_logs(filters, page, page_size)?;
        assert_eq!(logs.page, page, "{cell}: page echo");
        assert_eq!(logs.page_size, page_size, "{cell}: page size echo");
        assert_eq!(
            *total.get_or_insert(logs.total),
            logs.total,
            "{cell}: total must not depend on the page"
        );
        assert!(
            logs.data.len() <= page_size as usize,
            "{cell}: page too long"
        );
        if logs.data.is_empty() {
            // The first empty page is the one right past the end.
            assert_eq!(
                page,
                logs.total.div_ceil(page_size),
                "{cell}: empty page before the end"
            );
            return Ok((logs.total, rows));
        }
        rows.extend(logs.data);
    }
    panic!("{cell}: still getting rows after {max_page} pages");
}

/// Sum of the trend buckets (success is not reported per bucket and stays 0).
fn trend_totals(trends: &[DailyStats], cell: &str) -> Totals {
    let mut sum = Totals::default();
    for bucket in trends {
        assert_eq!(
            bucket.total_tokens,
            bucket.total_input_tokens + bucket.total_output_tokens,
            "{cell}: bucket {} total_tokens",
            bucket.date
        );
        sum.add(&Totals {
            requests: bucket.request_count,
            success: 0,
            input: bucket.total_input_tokens,
            output: bucket.total_output_tokens,
            cache_read: bucket.total_cache_read_tokens,
            cache_creation: bucket.total_cache_creation_tokens,
            cost: dec(&bucket.total_cost),
        });
    }
    sum
}

/// Checks one cell: get_usage_summary against the oracle, and get_provider_stats,
/// get_model_stats, get_daily_trends and get_usage_summary_by_app against the oracle and
/// against the summary.
fn assert_aggregates_match_oracle(fx: &Fixture, scope: &Scope) -> Result<(), AppError> {
    let db = &fx.db;
    let cell = scope.label();
    let (start, end) = (Some(scope.window.start), Some(scope.window.end));
    let hits = hits(fx, scope);
    let expected = expected_totals(&hits).rounded();

    // get_usage_summary == oracle.
    let summary = db.get_usage_summary(start, end, scope.app, scope.provider, scope.model)?;
    let actual = Totals::from_summary(&summary);
    assert_eq!(actual, expected, "{cell}: get_usage_summary");
    assert_eq!(
        summary.real_total_tokens,
        expected.input + expected.output + expected.cache_read + expected.cache_creation,
        "{cell}: real_total_tokens"
    );

    // get_provider_stats: per (provider_id, display name) == oracle, sum == summary.
    let provider_stats =
        db.get_provider_stats(start, end, scope.app, scope.provider, scope.model)?;
    let mut provider_groups: BTreeMap<(String, String), Group> = BTreeMap::new();
    let mut provider_sum = Group::default();
    let mut provider_success = 0;
    for stat in &provider_stats {
        let cost = dec(&stat.total_cost);
        provider_groups
            .entry((stat.provider_id.clone(), stat.provider_name.clone()))
            .or_default()
            .add(stat.request_count, stat.total_tokens, cost);
        provider_sum.add(stat.request_count, stat.total_tokens, cost);
        provider_success += success_count(stat.success_rate, stat.request_count);
    }
    let mut expected_provider_groups: BTreeMap<(String, String), Group> = BTreeMap::new();
    for hit in &hits {
        let group = hit.totals.group();
        expected_provider_groups
            .entry((hit.provider_id.to_string(), hit.provider_name.clone()))
            .or_default()
            .add(group.requests, group.tokens, group.cost);
    }
    let expected_provider_groups: BTreeMap<_, _> = expected_provider_groups
        .into_iter()
        .map(|(key, group)| (key, group.rounded()))
        .collect();
    assert_eq!(
        provider_groups, expected_provider_groups,
        "{cell}: get_provider_stats groups"
    );
    assert_eq!(
        provider_sum,
        actual.group(),
        "{cell}: sum(get_provider_stats) != summary"
    );
    assert_eq!(
        provider_success, actual.success,
        "{cell}: provider success counts != summary"
    );

    // get_model_stats: per effective model == oracle, sum == summary.
    let model_stats = db.get_model_stats(start, end, scope.app, scope.provider, scope.model)?;
    let mut model_groups: BTreeMap<String, Group> = BTreeMap::new();
    for stat in &model_stats {
        let previous = model_groups.insert(
            stat.model.clone(),
            Group {
                requests: stat.request_count,
                tokens: stat.total_tokens,
                cost: dec(&stat.total_cost),
            },
        );
        assert!(
            previous.is_none(),
            "{cell}: model {} listed twice",
            stat.model
        );
    }
    let mut expected_model_groups: BTreeMap<String, Group> = BTreeMap::new();
    for hit in &hits {
        let group = hit.totals.group();
        expected_model_groups
            .entry(hit.model.to_string())
            .or_default()
            .add(group.requests, group.tokens, group.cost);
    }
    let expected_model_groups: BTreeMap<_, _> = expected_model_groups
        .into_iter()
        .map(|(key, group)| (key, group.rounded()))
        .collect();
    assert_eq!(
        model_groups, expected_model_groups,
        "{cell}: get_model_stats groups"
    );
    let model_sum = model_groups.values().fold(Group::default(), |mut acc, g| {
        acc.add(g.requests, g.tokens, g.cost);
        acc
    });
    assert_eq!(
        model_sum,
        actual.group(),
        "{cell}: sum(get_model_stats) != summary"
    );

    // get_daily_trends: buckets sum to the summary (rollups included on day buckets).
    let trends = db.get_daily_trends(start, end, scope.app, scope.provider, scope.model)?;
    assert_eq!(
        trend_totals(&trends, &cell),
        actual.clone().without_success(),
        "{cell}: sum(get_daily_trends) != summary"
    );

    // get_usage_summary_by_app has no app filter: for app=None every entry matches the
    // oracle of its (folded) app and the entries add up to the summary; for app=Some(a)
    // the entry of `a` is the summary.
    let by_app = db.get_usage_summary_by_app(start, end, scope.provider, scope.model)?;
    let mut actual_by_app: BTreeMap<&str, Totals> = BTreeMap::new();
    for entry in &by_app {
        let previous = actual_by_app.insert(&entry.app_type, Totals::from_summary(&entry.summary));
        assert!(
            previous.is_none(),
            "{cell}: app {} listed twice",
            entry.app_type
        );
    }
    match scope.app {
        None => {
            let mut expected_by_app: BTreeMap<&str, Totals> = BTreeMap::new();
            for hit in &hits {
                expected_by_app.entry(hit.app).or_default().add(&hit.totals);
            }
            let expected_by_app: BTreeMap<_, _> = expected_by_app
                .into_iter()
                .map(|(app, totals)| (app, totals.rounded()))
                .collect();
            assert_eq!(actual_by_app, expected_by_app, "{cell}: by_app entries");
            let mut by_app_sum = Totals::default();
            for totals in actual_by_app.values() {
                by_app_sum.add(totals);
            }
            assert_eq!(by_app_sum, actual, "{cell}: sum(by_app) != summary");
        }
        Some(app) => {
            let entry = actual_by_app.get(app).cloned().unwrap_or_default();
            assert_eq!(entry, actual, "{cell}: by_app[{app}] != summary");
        }
    }
    Ok(())
}

#[test]
fn summary_and_breakdowns_agree_with_oracle_across_filter_matrix() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    let cells = matrix(&fx);
    assert_eq!(cells.len(), 90);
    for scope in &cells {
        assert_aggregates_match_oracle(&fx, scope)?;
    }
    Ok(())
}

#[test]
fn request_logs_match_oracle_and_paginate_across_filter_matrix() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    for scope in &matrix(&fx) {
        let cell = scope.label();
        let expected = expected_log_ids(&fx, scope, None);
        let (total, rows) = collect_log_pages(&fx.db, &scope.log_filters(None), 7, &cell)?;
        assert_eq!(total as usize, expected.len(), "{cell}: total");
        let ids: Vec<&str> = rows.iter().map(|row| row.request_id.as_str()).collect();
        assert_eq!(ids, expected, "{cell}: pages concatenated newest first");
    }
    Ok(())
}

#[test]
fn request_logs_filter_by_status_and_keep_inclusive_bounds() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    let windows = fx.windows();
    let all_time = windows[2];

    for app in [None, Some("claude"), Some("codex"), Some("gemini")] {
        let scope = Scope {
            app,
            provider: None,
            model: None,
            window: all_time,
        };
        let unfiltered = fx.db.get_request_logs(&scope.log_filters(None), 0, 100)?;
        let mut per_status_total = 0;
        for status in [200u16, 429, 500] {
            let cell = format!("{} status={status}", scope.label());
            let expected = expected_log_ids(&fx, &scope, Some(status));
            let logs = fx
                .db
                .get_request_logs(&scope.log_filters(Some(status)), 0, 100)?;
            assert_eq!(logs.total as usize, expected.len(), "{cell}: total");
            let ids: Vec<&str> = logs.data.iter().map(|r| r.request_id.as_str()).collect();
            assert_eq!(ids, expected, "{cell}: rows");
            assert!(logs.data.iter().all(|r| r.status_code == status), "{cell}");
            per_status_total += logs.total;
        }
        assert_eq!(per_status_total, unfiltered.total, "{}", scope.label());
    }

    // Both bounds are inclusive, in the request log and in the aggregates.
    let target = fx.row("c06");
    let at = target.created_at;
    for (label, start, end, included) in [
        ("end == created_at", at - 3600, at, true),
        ("start == created_at", at, at + 3600, true),
        ("end one second earlier", at - 3600, at - 1, false),
        ("start one second later", at + 1, at + 3600, false),
    ] {
        let scope = Scope {
            app: None,
            provider: None,
            model: None,
            window: Window { label, start, end },
        };
        let logs = fx.db.get_request_logs(&scope.log_filters(None), 0, 100)?;
        let ids: Vec<&str> = logs.data.iter().map(|r| r.request_id.as_str()).collect();
        assert_eq!(ids.contains(&"c06"), included, "{label}: {ids:?}");
        assert_eq!(ids, expected_log_ids(&fx, &scope, None), "{label}");
        assert_aggregates_match_oracle(&fx, &scope)?;
    }
    Ok(())
}

type StatusClassSpec = (&'static str, fn(i64) -> bool);

const STATUS_CLASSES: [StatusClassSpec; 4] = [
    ("success", |status| (200..300).contains(&status)),
    ("error", |status| !(200..300).contains(&status)),
    ("client_error", |status| (400..500).contains(&status)),
    ("server_error", |status| status >= 500),
];

#[test]
fn request_logs_filter_by_status_class_across_filter_matrix() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    for scope in &matrix(&fx) {
        let unfiltered = fx
            .db
            .get_request_logs(&scope.log_filters(None), 0, 1000)?
            .total;
        let mut totals = BTreeMap::new();
        for (class, keep) in STATUS_CLASSES {
            let cell = format!("{} class={class}", scope.label());
            let filters = LogFilters {
                status_class: Some(class.to_string()),
                ..scope.log_filters(None)
            };
            let expected = expected_log_ids_where(&fx, scope, |row| keep(row.status));
            let (total, rows) = collect_log_pages(&fx.db, &filters, 7, &cell)?;
            assert_eq!(total as usize, expected.len(), "{cell}: total");
            let ids: Vec<&str> = rows.iter().map(|row| row.request_id.as_str()).collect();
            assert_eq!(ids, expected, "{cell}: pages concatenated newest first");
            totals.insert(class, total);
        }
        assert_eq!(
            totals["success"] + totals["error"],
            unfiltered,
            "{}: success + error",
            scope.label()
        );
    }

    let mut filters = LogFilters {
        status_class: Some("teapot".to_string()),
        ..LogFilters::default()
    };
    assert!(matches!(
        fx.db.get_request_logs(&filters, 0, 10),
        Err(AppError::InvalidInput(_))
    ));
    filters.status_class = Some("ERROR".to_string());
    assert!(fx.db.get_request_logs(&filters, 0, 10).is_err());
    Ok(())
}

#[test]
fn request_logs_search_is_a_literal_case_insensitive_substring() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    let all_time = fx.windows()[2];
    // The fixture has no error messages and stores request_model = model, so the oracle
    // only needs request_id and model.
    let matches = |row: &FixtureRow, term: &str| {
        let term = term.to_lowercase();
        row.request_id.to_lowercase().contains(&term) || row.model.to_lowercase().contains(&term)
    };
    for app in [None, Some("claude"), Some("codex")] {
        let scope = Scope {
            app,
            provider: None,
            model: None,
            window: all_time,
        };
        for term in ["alias", "GPT", "c1", " sonnet ", "%", "_", "5%5", "4_6"] {
            for class in [None, Some("success"), Some("error")] {
                let keep = |status: i64| {
                    class.is_none_or(|class| {
                        let (_, keep) = STATUS_CLASSES
                            .iter()
                            .find(|(name, _)| *name == class)
                            .expect("known status class");
                        keep(status)
                    })
                };
                let cell = format!("{} search={term:?} class={class:?}", scope.label());
                let filters = LogFilters {
                    search: Some(term.to_string()),
                    status_class: class.map(str::to_string),
                    ..scope.log_filters(None)
                };
                let expected = expected_log_ids_where(&fx, &scope, |row| {
                    keep(row.status) && matches(row, term.trim())
                });
                let (total, rows) = collect_log_pages(&fx.db, &filters, 3, &cell)?;
                assert_eq!(total as usize, expected.len(), "{cell}: total");
                let ids: Vec<&str> = rows.iter().map(|row| row.request_id.as_str()).collect();
                assert_eq!(ids, expected, "{cell}: rows");
            }
        }
    }

    // LIKE wildcards in the term are literal: nothing in the fixture contains them.
    for term in ["%", "_", "5%5", "4_6"] {
        let filters = LogFilters {
            search: Some(term.to_string()),
            ..LogFilters::default()
        };
        assert_eq!(fx.db.get_request_logs(&filters, 0, 10)?.total, 0, "{term}");
    }
    Ok(())
}

#[test]
fn request_detail_lookup() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    let logs = fx.db.get_request_logs(&LogFilters::default(), 0, 1000)?;
    let counted = fx.rows.iter().filter(|r| r.counted).count();
    assert_eq!(logs.total as usize, counted);
    assert_eq!(logs.data.len(), counted);

    // Every listed row resolves to a detail equal to its list row. The detail SELECT joins
    // providers, so a bare column shared with that table (e.g. `created_at`) would make the
    // statement fail to prepare for every id.
    for row in &logs.data {
        let detail = fx
            .db
            .get_request_detail(&row.request_id)?
            .unwrap_or_else(|| panic!("{}: listed row has no detail", row.request_id));
        assert_eq!(
            format!("{detail:?}"),
            format!("{row:?}"),
            "{}: detail != list row",
            row.request_id
        );
    }

    // Rows hidden from the aggregates and the list by the session dedup still resolve.
    for hidden in fx.rows.iter().filter(|r| !r.counted) {
        let detail = fx
            .db
            .get_request_detail(hidden.request_id)?
            .unwrap_or_else(|| panic!("{}: hidden row has no detail", hidden.request_id));
        assert_eq!(detail.request_id, hidden.request_id);
        assert_eq!(detail.provider_id, hidden.provider_id);
        assert_eq!(detail.app_type, hidden.app_type);
        assert_eq!(detail.model, hidden.model);
        assert_eq!(detail.created_at, hidden.created_at);
        assert_eq!(detail.status_code as i64, hidden.status);
        assert_eq!(dec(&detail.total_cost_usd), dec(hidden.cost));
        assert_eq!(detail.data_source.as_deref(), Some(hidden.data_source));
        assert_eq!(
            detail.provider_name,
            Some(display_name(hidden.provider_id, hidden.app_type))
        );
    }

    assert!(fx.db.get_request_detail("no-such-request")?.is_none());
    Ok(())
}

#[test]
fn request_log_reads_do_not_change_aggregates() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    let costs = |db: &Database| -> Result<Vec<(String, String)>, AppError> {
        let conn = lock_conn!(db.conn);
        let mut stmt = conn.prepare(
            "SELECT request_id, total_cost_usd FROM proxy_request_logs ORDER BY request_id",
        )?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    };

    let window = fx.windows()[2];
    let (start, end) = (Some(window.start), Some(window.end));
    let costs_before = costs(&fx.db)?;
    let summary_before = fx.db.get_usage_summary(start, end, None, None, None)?;

    let listed = fx.db.get_request_logs(&LogFilters::default(), 0, 1000)?;
    assert!(!listed.data.is_empty());

    assert_eq!(costs(&fx.db)?, costs_before);
    let summary_after = fx.db.get_usage_summary(start, end, None, None, None)?;
    assert_eq!(
        Totals::from_summary(&summary_after),
        Totals::from_summary(&summary_before)
    );
    Ok(())
}

#[test]
fn rollups_follow_full_local_day_bounds() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    let windows = fx.windows();

    // A window inside one rolled-up day: the bounds are empty, the rollups of that day are
    // left out and only the detail row c17 is counted.
    let inside = windows[4];
    let bounds = compute_rollup_date_bounds(Some(inside.start), Some(inside.end))?;
    assert!(bounds.is_empty, "{bounds:?}");
    let summary =
        fx.db
            .get_usage_summary(Some(inside.start), Some(inside.end), None, None, None)?;
    assert_eq!(summary.total_requests, 1);
    assert_eq!(summary.total_input_tokens, 650);
    assert_eq!(summary.total_output_tokens, 130);
    assert_eq!(dec(&summary.total_cost), dec("0.005"));

    // A window starting mid-day on day 42 and ending mid-day yesterday counts the rollups
    // of the full days 41 and 40 only.
    let mid_day = windows[3];
    let bounds = compute_rollup_date_bounds(Some(mid_day.start), Some(mid_day.end))?;
    assert_eq!(
        bounds.start.as_deref(),
        Some(day(fx.today, 41).format("%Y-%m-%d").to_string().as_str())
    );
    assert_eq!(
        bounds.end.as_deref(),
        Some(day(fx.today, 2).format("%Y-%m-%d").to_string().as_str())
    );
    let summary = fx.db.get_usage_summary(
        Some(mid_day.start),
        Some(mid_day.end),
        Some("codex"),
        None,
        None,
    )?;
    // Rollups of day 40 (8 requests), plus the codex rows from yesterday before noon and
    // from 3 days ago.
    let expected_ids = ["x05", "x08", "x09", "x10", "x11", "x15"];
    let scope = Scope {
        app: Some("codex"),
        provider: None,
        model: None,
        window: mid_day,
    };
    let mut ids = expected_log_ids(&fx, &scope, None);
    ids.sort_unstable();
    assert_eq!(ids, expected_ids);
    assert_eq!(summary.total_requests, 8 + expected_ids.len() as u64);
    Ok(())
}

/// The 00:00-23:59 window of the day `days_ago` days before `today`, if that local day is a
/// regular one: at most 24 h long, and its rollup bounds are exactly that day.
fn regular_local_day(today: NaiveDate, days_ago: u64) -> Option<(i64, i64)> {
    let date = day(today, days_ago).format("%Y-%m-%d").to_string();
    let (start, end) = (ts(today, days_ago, 0, 0), ts(today, days_ago, 23, 59));
    let bounds = compute_rollup_date_bounds(Some(start), Some(end)).ok()?;
    let whole_day = bounds.start.as_deref() == Some(date.as_str())
        && bounds.end.as_deref() == Some(date.as_str());
    (whole_day && end - start <= 24 * 60 * 60).then_some((start, end))
}

#[test]
fn hourly_trend_counts_rollups_of_a_fully_covered_day() -> Result<(), AppError> {
    let fx = Fixture::new()?;
    // One rolled-up day from 00:00 to 23:59: the rollup bounds cover the whole day, so the
    // summary counts its rollups, and although the range is shorter than 24 h (the hourly
    // trend branch) the trend must count them too. `(days_ago, summary requests, detail
    // rows)`: day 41 holds c17 plus the claude-desktop (5) and Claude session (6) rollups,
    // day 40 the claude (12) and codex (8) rollups. Day 40 stands in when a DST change makes
    // day 41 longer than 24 h (the daily branch) or skips its midnight (empty rollup
    // bounds); no zone changes its clocks on two consecutive days.
    let (start, end, summary_requests, detail_requests) = [(41, 12, 1), (40, 20, 0)]
        .into_iter()
        .find_map(|(days_ago, summary, detail)| {
            regular_local_day(fx.today, days_ago).map(|(start, end)| (start, end, summary, detail))
        })
        .expect("day 41 or day 40 is a regular local day");
    let window = Window {
        label: "one full rolled-up day",
        start,
        end,
    };

    let summary = fx
        .db
        .get_usage_summary(Some(start), Some(end), None, None, None)?;
    assert_eq!(summary.total_requests, summary_requests);

    let trends = fx
        .db
        .get_daily_trends(Some(start), Some(end), None, None, None)?;
    assert!(trends.len() <= 24, "hourly buckets: {}", trends.len());
    // Rollups have no hour resolution: they land in the bucket holding the day's midnight,
    // which is the first one here; the detail rows of these days are later in the day.
    assert_eq!(
        trends[0].request_count,
        summary_requests - detail_requests,
        "rollups belong to the midnight bucket"
    );

    for app in [None, Some("claude"), Some("codex"), Some("gemini")] {
        for provider in [None, Some(ALPHA), Some(BETA), Some(CLAUDE_SESSION)] {
            for model in [None, Some(SONNET), Some(GPT)] {
                let scope = Scope {
                    app,
                    provider,
                    model,
                    window,
                };
                let cell = scope.label();
                let summary =
                    fx.db
                        .get_usage_summary(Some(start), Some(end), app, provider, model)?;
                let summary = Totals::from_summary(&summary);
                assert_eq!(
                    summary,
                    expected_totals(&hits(&fx, &scope)).rounded(),
                    "{cell}: get_usage_summary"
                );
                let trends =
                    fx.db
                        .get_daily_trends(Some(start), Some(end), app, provider, model)?;
                assert_eq!(
                    trend_totals(&trends, &cell),
                    summary.without_success(),
                    "{cell}: sum(hourly get_daily_trends) != summary"
                );
            }
        }
    }
    Ok(())
}

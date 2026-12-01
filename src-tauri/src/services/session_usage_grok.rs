//! Grok Build local session usage (FEAT-11).
//!
//! Grok Build appends every ACP session update to
//! `~/.grok/sessions/<url-encoded cwd>/<session id>/updates.jsonl`. A finished
//! turn is one line:
//!
//! ```json
//! {"timestamp":1750000000,"method":"_x.ai/session/update","params":{
//!   "sessionId":"…","update":{"sessionUpdate":"turn_completed","usage":{
//!     "inputTokens":100,"outputTokens":20,"cachedReadTokens":40,
//!     "cacheCreationTokens":0,"reasoningTokens":10,"costUsdTicks":185192000,
//!     "modelUsage":{"grok-4.5-build":{…same fields per model…}}}},
//!   "_meta":{"eventId":"…","agentTimestampMs":1750000000123}}}
//! ```
//!
//! Where the format comes from: Grok Build is closed source and no log
//! sample was available, so the field names and their meaning follow the
//! open-source Grok adapter of ccusage (MIT; `rust/adapters/grok/src/parser.rs`
//! at v20.1.2), which parses these files for Grok CLI 1.0.0–1.0.45:
//! - `inputTokens` is the whole prompt, *including* `cachedReadTokens` and
//!   `cacheCreationTokens` (stored here with TOTAL input semantics, like the
//!   proxy logs for `grokbuild`);
//! - `outputTokens` already includes `reasoningTokens`;
//! - `costUsdTicks` is the cost Grok recorded, in 1e-10 USD;
//! - `_meta.agentTimestampMs` is Unix ms, the envelope `timestamp` Unix s;
//! - `modelUsage` splits a turn per model; without it the top-level usage
//!   belongs to `summary.json`'s `current_model_id`.
//!
//! The parser has not been checked against a real Grok Build log yet; it only
//! reads lines that match this shape and ignores everything else.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::proxy::usage::calculator::CostCalculator;
use crate::proxy::usage::parser::TokenUsage;
use crate::services::session_usage::{
    get_sync_state, metadata_modified_nanos, update_sync_state, SessionSyncResult,
};
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_TOTAL;
use crate::services::usage_stats::{find_model_pricing, should_skip_session_insert, DedupKey};
use rust_decimal::Decimal;
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const APP_TYPE: &str = "grokbuild";
const DATA_SOURCE: &str = "grokbuild_session";
const PROVIDER_ID: &str = "_grokbuild_session";
const UPDATES_FILE: &str = "updates.jsonl";
/// `costUsdTicks` unit: 1 tick = 1e-10 USD.
const COST_TICKS_SCALE: u32 = 10;

/// One `turn_completed` usage row (one per model of the turn).
#[derive(Debug, Clone, PartialEq, Eq)]
struct GrokTurn {
    request_id: String,
    session_id: String,
    model: String,
    /// Whole prompt, cache reads and writes included (TOTAL semantics).
    input: u32,
    /// Output, reasoning included.
    output: u32,
    cache_read: u32,
    cache_creation: u32,
    cost_ticks: u64,
    /// Unix seconds.
    created_at: i64,
}

/// Session id, project and default model from the session directory.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SessionMeta {
    session_id: String,
    project: Option<String>,
    default_model: Option<String>,
}

pub fn sync_grok_usage(db: &Database) -> Result<SessionSyncResult, AppError> {
    let result = sync_grok_usage_in(db, &crate::grok_config::get_grok_config_dir());
    crate::services::usage_stats::insights::sync_status::record(APP_TYPE, &result);
    result
}

fn sync_grok_usage_in(db: &Database, grok_dir: &Path) -> Result<SessionSyncResult, AppError> {
    let files = collect_update_files(grok_dir);
    let mut result = SessionSyncResult {
        imported: 0,
        skipped: 0,
        files_scanned: files.len() as u32,
        errors: vec![],
    };
    for file in &files {
        match sync_single_file(db, file) {
            Ok((imported, skipped)) => {
                result.imported += imported;
                result.skipped += skipped;
            }
            Err(e) => {
                let msg = format!("Grok Build 会话文件解析失败 {}: {e}", file.display());
                log::warn!("[GROK-SYNC] {msg}");
                result.errors.push(msg);
            }
        }
    }
    if result.imported > 0 {
        log::info!(
            "[GROK-SYNC] 同步完成: 导入 {} 条, 跳过 {} 条, 扫描 {} 个文件",
            result.imported,
            result.skipped,
            result.files_scanned
        );
    }
    Ok(result)
}

/// `sessions/<project>/<session>/updates.jsonl` (and the same under
/// `archived_sessions`, which the Session Manager also reads).
fn collect_update_files(grok_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for root in ["sessions", "archived_sessions"] {
        collect_named(&grok_dir.join(root), 4, &mut files);
    }
    files.sort();
    files
}

fn collect_named(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth > 0 {
                collect_named(&path, depth - 1, out);
            }
        } else if kind.is_file() && entry.file_name() == UPDATES_FILE {
            out.push(path);
        }
    }
}

/// Reads only what was appended since the last sync (the offset is the byte
/// position after the last complete line); a file that shrank is re-read.
fn sync_single_file(db: &Database, path: &Path) -> Result<(u32, u32), AppError> {
    let path_str = path.to_string_lossy().to_string();
    let metadata = fs::metadata(path).map_err(|e| AppError::io(path, e))?;
    let modified = metadata_modified_nanos(&metadata);
    let (last_modified, last_offset) = get_sync_state(db, &path_str)?;
    if modified <= last_modified {
        return Ok((0, 0));
    }
    let len = metadata.len();
    let start = match u64::try_from(last_offset) {
        Ok(offset) if offset <= len => offset,
        _ => 0,
    };

    let mut file = fs::File::open(path).map_err(|e| AppError::io(path, e))?;
    file.seek(SeekFrom::Start(start))
        .map_err(|e| AppError::io(path, e))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| AppError::io(path, e))?;
    // Leave a partially written last line for the next sync.
    let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let text = String::from_utf8_lossy(&bytes[..complete]);

    let meta = load_session_meta(path);
    let turns = parse_turns(&text, &meta);
    let mut imported = 0;
    let mut skipped = 0;
    for turn in &turns {
        match insert_turn(db, turn) {
            Ok(true) => imported += 1,
            Ok(false) => skipped += 1,
            Err(e) => {
                log::warn!("[GROK-SYNC] 插入失败 ({}): {e}", turn.request_id);
                skipped += 1;
            }
        }
    }

    if let Some(project) = meta.project.as_deref() {
        let conn = lock_conn!(db.conn);
        let mut sessions: Vec<&str> = turns.iter().map(|t| t.session_id.as_str()).collect();
        sessions.dedup();
        for session in sessions {
            if let Err(e) = crate::services::usage_stats::insights::projects::attribute_session(
                &conn, session, project,
            ) {
                log::debug!("[GROK-SYNC] 项目归因失败 {session}: {e}");
            }
        }
    }

    let offset = start + complete as u64;
    update_sync_state(
        db,
        &path_str,
        modified,
        i64::try_from(offset).unwrap_or(i64::MAX),
    )?;
    Ok((imported, skipped))
}

fn load_session_meta(updates: &Path) -> SessionMeta {
    let session_dir = updates.parent();
    let mut meta = SessionMeta {
        session_id: session_dir
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown".to_string()),
        // The project directory is the URL-encoded working directory.
        project: session_dir
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .map(|name| {
                percent_encoding::percent_decode_str(name)
                    .decode_utf8()
                    .map(|decoded| decoded.into_owned())
                    .unwrap_or_else(|_| name.to_string())
            }),
        default_model: None,
    };
    let summary = fs::read_to_string(updates.with_file_name("summary.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    if let Some(summary) = summary {
        let non_empty = |v: Option<&Value>| {
            v.and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        if let Some(id) = non_empty(summary.pointer("/info/id")) {
            meta.session_id = id;
        }
        if let Some(cwd) = non_empty(summary.pointer("/info/cwd"))
            .or_else(|| non_empty(summary.get("git_root_dir")))
        {
            meta.project = Some(cwd);
        }
        meta.default_model = non_empty(summary.get("current_model_id"));
    }
    meta
}

fn parse_turns(text: &str, meta: &SessionMeta) -> Vec<GrokTurn> {
    let mut turns = Vec::new();
    for line in text.lines() {
        // Most lines are tool calls and message chunks: skip them unparsed.
        if !line.contains("\"turn_completed\"") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        turns.extend(parse_turn_line(&value, meta));
    }
    turns
}

fn parse_turn_line(value: &Value, meta: &SessionMeta) -> Vec<GrokTurn> {
    let Some(params) = value.get("params") else {
        return Vec::new();
    };
    let Some(update) = params.get("update") else {
        return Vec::new();
    };
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("turn_completed") {
        return Vec::new();
    }
    let Some(usage) = update.get("usage").filter(|u| u.is_object()) else {
        return Vec::new();
    };
    let grok_meta = params.get("_meta");
    let Some(created_at) = grok_meta
        .and_then(|m| m.get("agentTimestampMs"))
        .and_then(as_i64)
        .filter(|ms| *ms > 0)
        .map(|ms| ms / 1000)
        .or_else(|| value.get("timestamp").and_then(as_i64).filter(|s| *s > 0))
    else {
        return Vec::new();
    };
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| meta.session_id.clone());
    let event_id = grok_meta
        .and_then(|m| m.get("eventId"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());

    let per_model: Vec<(String, &Value)> = match usage.get("modelUsage").and_then(Value::as_object)
    {
        Some(models) if !models.is_empty() => {
            let mut rows: Vec<_> = models.iter().map(|(m, u)| (m.clone(), u)).collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            rows
        }
        _ => vec![(
            meta.default_model
                .clone()
                .unwrap_or_else(|| "unknown".to_string()),
            usage,
        )],
    };

    per_model
        .into_iter()
        .filter_map(|(model, usage)| {
            let field = |name: &str| usage.get(name).and_then(as_u64).unwrap_or(0);
            let input = field("inputTokens");
            let cache_read = field("cachedReadTokens").min(input);
            let cache_creation = field("cacheCreationTokens").min(input - cache_read);
            let output = field("outputTokens");
            if input == 0 && output == 0 && field("reasoningTokens") == 0 {
                return None;
            }
            let model = if model.trim().is_empty() {
                "unknown".to_string()
            } else {
                model
            };
            let request_id = match event_id {
                Some(event) => format!("{DATA_SOURCE}:{session_id}:{event}:{model}"),
                // No event id: the content identifies the row (same as ccusage).
                None => format!(
                    "{DATA_SOURCE}:{session_id}:{created_at}:{model}:{input}:{output}:{cache_read}:{cache_creation}"
                ),
            };
            Some(GrokTurn {
                request_id,
                session_id: session_id.clone(),
                model,
                input: clamp_u32(input),
                output: clamp_u32(output),
                cache_read: clamp_u32(cache_read),
                cache_creation: clamp_u32(cache_creation),
                cost_ticks: field("costUsdTicks"),
                created_at,
            })
        })
        .collect()
}

fn as_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn as_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|n| n as i64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn clamp_u32(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `grok-4.5-build` → `grok-4.5`, `grok-4.5-build-fast` → `grok-4.5-fast`
/// (Grok Build's model ids carry a `-build` marker the price list does not).
fn pricing_candidates(model: &str) -> Vec<String> {
    let mut out = vec![model.to_string()];
    let normalized = match model.strip_suffix("-build-fast") {
        Some(base) => format!("{base}-fast"),
        None => model.strip_suffix("-build").unwrap_or(model).to_string(),
    };
    if normalized != model {
        out.push(normalized);
    }
    out
}

fn insert_turn(db: &Database, turn: &GrokTurn) -> Result<bool, AppError> {
    let conn = lock_conn!(db.conn);
    let dedup_key = DedupKey {
        app_type: APP_TYPE,
        model: &turn.model,
        input_tokens: turn.input,
        output_tokens: turn.output,
        cache_read_tokens: turn.cache_read,
        cache_creation_tokens: turn.cache_creation,
        created_at: turn.created_at,
    };
    if should_skip_session_insert(&conn, &turn.request_id, &dedup_key)? {
        return Ok(false);
    }

    let usage = TokenUsage {
        input_tokens: turn.input,
        output_tokens: turn.output,
        cache_read_tokens: turn.cache_read,
        cache_creation_tokens: turn.cache_creation,
        cache_creation_1h_tokens: 0,
        model: Some(turn.model.clone()),
        message_id: None,
    };
    let pricing = pricing_candidates(&turn.model)
        .iter()
        .find_map(|candidate| find_model_pricing(&conn, candidate));
    let costs = match pricing {
        Some(p) => {
            let cost = CostCalculator::calculate_for_app(APP_TYPE, &usage, &p, Decimal::ONE);
            [
                cost.input_cost,
                cost.output_cost,
                cost.cache_read_cost,
                cost.cache_creation_cost,
                cost.total_cost,
            ]
        }
        // No price for this model: fall back to the cost Grok recorded.
        None => {
            let recorded =
                Decimal::from(turn.cost_ticks) / Decimal::from(10u64.pow(COST_TICKS_SCALE));
            [
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::ZERO,
                recorded,
            ]
        }
    };
    let [input_cost, output_cost, cache_read_cost, cache_creation_cost, total_cost] =
        costs.map(|d| d.normalize().to_string());

    conn.execute(
        "INSERT OR IGNORE INTO proxy_request_logs (
            request_id, provider_id, app_type, model, request_model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            input_token_semantics,
            input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
            latency_ms, first_token_ms, status_code, error_message, session_id,
            provider_type, is_streaming, cost_multiplier, created_at, data_source
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        rusqlite::params![
            turn.request_id,
            PROVIDER_ID,
            APP_TYPE,
            turn.model,
            turn.model,
            turn.input,
            turn.output,
            turn.cache_read,
            turn.cache_creation,
            INPUT_TOKEN_SEMANTICS_TOTAL,
            input_cost,
            output_cost,
            cache_read_cost,
            cache_creation_cost,
            total_cost,
            0i64,
            Option::<i64>::None,
            200i64,
            Option::<String>::None,
            turn.session_id,
            Some(DATA_SOURCE),
            1i64,
            "1.0",
            turn.created_at,
            DATA_SOURCE,
        ],
    )
    .map_err(|e| AppError::Database(format!("插入 Grok Build 会话日志失败: {e}")))?;

    let inserted = conn.changes() > 0;
    if inserted {
        crate::usage_events::notify_log_recorded();
    }
    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fixture lines follow ccusage's Grok adapter tests (see the module docs).
    const COST_LINE: &str = r#"{"timestamp":1750000000,"method":"_x.ai/session/update","params":{"sessionId":"sess-1","update":{"sessionUpdate":"turn_completed","usage":{"inputTokens":18444,"outputTokens":130,"cachedReadTokens":11264,"reasoningTokens":73,"costUsdTicks":185192000,"modelUsage":{"grok-4.5-build":{"inputTokens":18444,"outputTokens":130,"cachedReadTokens":11264,"reasoningTokens":73,"costUsdTicks":185192000}}}},"_meta":{"eventId":"evt-cost","agentTimestampMs":1750000123456}}}"#;

    fn meta() -> SessionMeta {
        SessionMeta {
            session_id: "dir-session".into(),
            project: Some("/work/proj".into()),
            default_model: Some("grok-4.5".into()),
        }
    }

    #[test]
    fn parses_a_turn_with_model_usage() {
        let turns = parse_turns(COST_LINE, &meta());
        assert_eq!(
            turns,
            vec![GrokTurn {
                request_id: "grokbuild_session:sess-1:evt-cost:grok-4.5-build".into(),
                session_id: "sess-1".into(),
                model: "grok-4.5-build".into(),
                input: 18444,
                output: 130,
                cache_read: 11264,
                cache_creation: 0,
                cost_ticks: 185_192_000,
                // agentTimestampMs wins over the envelope seconds.
                created_at: 1_750_000_123,
            }]
        );
    }

    #[test]
    fn ignores_other_updates_and_empty_turns() {
        let text = [
            r#"{"timestamp":1750000001,"params":{"update":{"sessionUpdate":"tool_call"}}}"#,
            r#"{"timestamp":1750000002,"params":{"update":{"sessionUpdate":"turn_completed"},"_meta":{"eventId":"no-usage"}}}"#,
            r#"{"timestamp":1750000003,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"inputTokens":0,"outputTokens":0,"modelUsage":{"grok-4.5":{"inputTokens":0,"outputTokens":0}}}},"_meta":{"eventId":"zero"}}}"#,
            r#"{"params":{"update":{"sessionUpdate":"turn_completed","usage":{"inputTokens":1,"outputTokens":1}}}}"#,
            "not json \"turn_completed\"",
        ]
        .join("\n");
        assert!(parse_turns(&text, &meta()).is_empty());
    }

    #[test]
    fn top_level_usage_uses_the_summary_model_and_envelope_seconds() {
        let line = r#"{"timestamp":1750000000,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"inputTokens":50,"outputTokens":5,"cachedReadTokens":10,"cacheCreationTokens":25,"reasoningTokens":2}},"_meta":{"eventId":"evt-top"}}}"#;
        let turns = parse_turns(line, &meta());
        assert_eq!(turns.len(), 1);
        let turn = &turns[0];
        assert_eq!(turn.model, "grok-4.5");
        assert_eq!(turn.session_id, "dir-session");
        assert_eq!(turn.created_at, 1_750_000_000);
        assert_eq!(
            (
                turn.input,
                turn.output,
                turn.cache_read,
                turn.cache_creation
            ),
            (50, 5, 10, 25)
        );
    }

    #[test]
    fn splits_multi_model_turns_and_keys_rows_without_event_id_by_content() {
        let line = r#"{"timestamp":1750000100,"params":{"sessionId":"sess-m","update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"model-b":{"inputTokens":20,"outputTokens":4,"cachedReadTokens":5},"model-a":{"inputTokens":10,"outputTokens":2}}}}}}"#;
        let turns = parse_turns(line, &meta());
        let ids: Vec<_> = turns.iter().map(|t| t.request_id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "grokbuild_session:sess-m:1750000100:model-a:10:2:0:0",
                "grokbuild_session:sess-m:1750000100:model-b:20:4:5:0",
            ]
        );
    }

    #[test]
    fn cache_counts_never_exceed_the_input() {
        let line = r#"{"timestamp":1,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"inputTokens":10,"outputTokens":1,"cachedReadTokens":8,"cacheCreationTokens":9}},"_meta":{"eventId":"e"}}}"#;
        let turn = &parse_turns(line, &meta())[0];
        assert_eq!((turn.cache_read, turn.cache_creation), (8, 2));
    }

    #[test]
    fn pricing_candidates_strip_the_build_marker() {
        assert_eq!(
            pricing_candidates("grok-4.5-build"),
            vec!["grok-4.5-build", "grok-4.5"]
        );
        assert_eq!(
            pricing_candidates("grok-4.5-build-fast"),
            vec!["grok-4.5-build-fast", "grok-4.5-fast"]
        );
        assert_eq!(pricing_candidates("grok-4"), vec!["grok-4"]);
    }

    #[test]
    fn session_meta_reads_summary_and_decodes_the_project_dir() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir
            .path()
            .join("sessions")
            .join("%2Fwork%2Fproj")
            .join("s-1");
        fs::create_dir_all(&session).unwrap();
        let updates = session.join(UPDATES_FILE);
        fs::write(&updates, "").unwrap();
        assert_eq!(
            load_session_meta(&updates),
            SessionMeta {
                session_id: "s-1".into(),
                project: Some("/work/proj".into()),
                default_model: None,
            }
        );
        fs::write(
            session.join("summary.json"),
            r#"{"info":{"id":"canonical","cwd":"D:\\work\\proj"},"current_model_id":"grok-4.5-build"}"#,
        )
        .unwrap();
        assert_eq!(
            load_session_meta(&updates),
            SessionMeta {
                session_id: "canonical".into(),
                project: Some("D:\\work\\proj".into()),
                default_model: Some("grok-4.5-build".into()),
            }
        );
    }

    type Row = (String, i64, i64, i64, i64, i64, String, Option<String>);

    fn rows(db: &Database) -> Result<Vec<Row>, AppError> {
        let conn = lock_conn!(db.conn);
        let mut stmt = conn
            .prepare(
                "SELECT request_id, input_tokens, output_tokens, cache_read_tokens,
                        input_token_semantics, created_at, total_cost_usd, project
                 FROM proxy_request_logs WHERE data_source = 'grokbuild_session'
                 ORDER BY request_id",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        Ok(rows)
    }

    #[test]
    fn sync_imports_appended_turns_once() -> Result<(), AppError> {
        let db = Database::memory()?;
        let grok = tempfile::tempdir().unwrap();
        let session = grok
            .path()
            .join("sessions")
            .join("%2Fwork%2Fproj")
            .join("sess-1");
        fs::create_dir_all(&session).unwrap();
        let updates = session.join(UPDATES_FILE);
        let unpriced = COST_LINE.replace("grok-4.5-build", "grok-test-unpriced-build");
        // A partial last line is left for the next sync.
        fs::write(&updates, format!("{unpriced}\n{{\"params\":")).unwrap();

        let first = sync_grok_usage_in(&db, grok.path())?;
        assert_eq!((first.files_scanned, first.imported), (1, 1));
        let imported = rows(&db)?;
        assert_eq!(imported.len(), 1);
        let (_, input, output, cache_read, semantics, created_at, cost, project) = &imported[0];
        assert_eq!((*input, *output, *cache_read), (18444, 130, 11264));
        assert_eq!(*semantics, INPUT_TOKEN_SEMANTICS_TOTAL);
        assert_eq!(*created_at, 1_750_000_123);
        // No price for the model: the recorded 185192000 ticks = $0.0185192.
        assert_eq!(cost, "0.0185192");
        assert_eq!(project.as_deref(), Some("/work/proj"));

        // Unchanged file: nothing to do.
        let again = sync_grok_usage_in(&db, grok.path())?;
        assert_eq!(again.imported, 0);

        // Grok finishes the partial line and appends another turn.
        let second = COST_LINE.replace("evt-cost", "evt-2");
        let mut text = fs::read_to_string(&updates).unwrap();
        text.truncate(text.len() - "{\"params\":".len());
        text.push_str(&format!("{second}\n"));
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&updates, text).unwrap();
        let third = sync_grok_usage_in(&db, grok.path())?;
        assert_eq!(third.imported, 1);
        assert_eq!(rows(&db)?.len(), 2);
        Ok(())
    }

    #[test]
    fn collects_updates_under_sessions_and_archived_sessions_only() {
        let grok = tempfile::tempdir().unwrap();
        for rel in [
            "sessions/p/s1/updates.jsonl",
            "sessions/p/s1/chat_history.jsonl",
            "archived_sessions/p/s2/updates.jsonl",
            "logs/updates.jsonl",
        ] {
            let path = grok.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let found: Vec<_> = collect_update_files(grok.path())
            .into_iter()
            .map(|p| {
                p.strip_prefix(grok.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            found,
            vec![
                "archived_sessions/p/s2/updates.jsonl",
                "sessions/p/s1/updates.jsonl"
            ]
        );
    }
}

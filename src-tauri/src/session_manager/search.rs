//! Full-text search across session messages (UX-11).
//!
//! Message text is indexed in the `session_fts` FTS5 table (trigram
//! tokenizer: substring matches, CJK works) next to the session index
//! (FEAT-05). Updates are incremental: `session_fts_state` stores a stamp
//! per session (file size + mtime, or the last-activity time for sessions
//! read from SQLite stores) and only sessions whose stamp changed are
//! re-read. Listing sessions schedules a background sync.
//!
//! Privacy: text is passed through [`mask_secrets`] before it is indexed, so
//! the index never holds credentials and a search for a key finds nothing.
//! The index can be disabled (setting `session_search_index`); disabling
//! deletes every indexed message.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use super::mask::mask_secrets;
use super::{SessionMessage, SessionMeta};
use crate::database::dao::session_fts::{FtsRawHit, FtsSessionDoc};
use crate::database::Database;
use crate::error::AppError;

const SETTING_KEY: &str = "session_search_index";
/// Longest message text indexed (characters); tool dumps beyond this are cut.
const MAX_INDEXED_CHARS: usize = 64 * 1024;
/// Sessions re-indexed per database transaction.
const BATCH: usize = 25;
/// Matching messages considered per query (grouped into sessions).
const MAX_ROWS: u32 = 2_000;
const SNIPPET_CONTEXT: usize = 60;

/// A session with at least one matching message.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SessionSearchHit {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    /// Best matching message: excerpt with `\u0001` / `\u0002` around
    /// the matched text. Already masked.
    pub snippet: String,
    pub role: String,
    pub message_index: u32,
    /// Matching messages in this session (capped by the query limit).
    pub match_count: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SessionSearchStatus {
    pub enabled: bool,
    pub indexed_sessions: u32,
    /// A background sync is running.
    pub indexing: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct SessionSearchResult {
    pub hits: Vec<SessionSearchHit>,
    pub status: SessionSearchStatus,
}

/// What a sync changed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub indexed: usize,
    pub removed: usize,
}

fn attached() -> &'static Mutex<Option<Arc<Database>>> {
    static DB: OnceLock<Mutex<Option<Arc<Database>>>> = OnceLock::new();
    DB.get_or_init(|| Mutex::new(None))
}

static INDEXING: AtomicBool = AtomicBool::new(false);

/// Use `db` for the index (called once at startup).
pub fn attach_db(db: Arc<Database>) {
    *attached().lock().unwrap_or_else(|e| e.into_inner()) = Some(db);
}

pub(crate) fn attached_db() -> Option<Arc<Database>> {
    attached().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn is_enabled(db: &Database) -> bool {
    !matches!(
        db.get_setting(SETTING_KEY).ok().flatten().as_deref(),
        Some("false")
    )
}

pub fn status(db: &Database) -> Result<SessionSearchStatus, AppError> {
    Ok(SessionSearchStatus {
        enabled: is_enabled(db),
        indexed_sessions: db.fts_session_count()?,
        indexing: INDEXING.load(Ordering::SeqCst),
    })
}

/// Turn the index on or off. Turning it off deletes the indexed text.
pub fn set_enabled(db: &Database, enabled: bool) -> Result<SessionSearchStatus, AppError> {
    db.set_setting(SETTING_KEY, if enabled { "true" } else { "false" })?;
    if !enabled {
        db.fts_clear()?;
    }
    status(db)
}

/// Version stamp of a session's content; `None` = cannot be indexed.
pub fn stamp_for(meta: &SessionMeta) -> Option<String> {
    let source = meta.source_path.as_deref()?;
    if source.starts_with("sqlite:") {
        let ts = meta.last_active_at.or(meta.created_at)?;
        return Some(format!("ts:{ts}"));
    }
    let md = std::fs::metadata(Path::new(source)).ok()?;
    let mtime = md
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!("{}:{mtime}", md.len()))
}

fn prepare_text(content: &str) -> String {
    let cut: String = if content.chars().count() > MAX_INDEXED_CHARS {
        content.chars().take(MAX_INDEXED_CHARS).collect()
    } else {
        content.to_string()
    };
    mask_secrets(&cut).into_owned()
}

/// Bring the index in line with `sessions`: (re)index sessions whose stamp
/// changed and drop sessions that are gone. `load` reads a session's
/// messages (`provider_id`, `source_path`).
pub fn sync(
    db: &Database,
    sessions: &[SessionMeta],
    load: impl Fn(&str, &str) -> Result<Vec<SessionMessage>, String>,
) -> Result<SyncReport, AppError> {
    if !is_enabled(db) {
        return Ok(SyncReport::default());
    }
    let state = db.fts_load_state()?;
    let mut report = SyncReport::default();
    let mut live: HashSet<(String, String)> = HashSet::new();
    let mut batch: Vec<FtsSessionDoc> = Vec::new();
    let now = chrono::Utc::now().timestamp();

    for meta in sessions {
        let Some(source) = meta.source_path.clone() else {
            continue;
        };
        let key = (meta.provider_id.clone(), source.clone());
        live.insert(key.clone());
        let Some(stamp) = stamp_for(meta) else {
            continue;
        };
        if state.get(&key).is_some_and(|(_, s)| *s == stamp) {
            continue;
        }
        let messages = match load(&meta.provider_id, &source) {
            Ok(m) => m,
            Err(e) => {
                log::debug!("[sessions] search index skips {source}: {e}");
                continue;
            }
        };
        batch.push(FtsSessionDoc {
            provider: meta.provider_id.clone(),
            source_path: source,
            session_id: meta.session_id.clone(),
            stamp,
            messages: messages
                .iter()
                .enumerate()
                .filter(|(_, m)| !m.content.trim().is_empty())
                .map(|(i, m)| (i as i64, m.role.clone(), prepare_text(&m.content)))
                .collect(),
        });
        if batch.len() >= BATCH {
            report.indexed += batch.len();
            db.fts_apply(&batch, now)?;
            batch.clear();
            // Stop early when the index was disabled meanwhile.
            if !is_enabled(db) {
                db.fts_clear()?;
                return Ok(report);
            }
        }
    }
    if !batch.is_empty() {
        report.indexed += batch.len();
        db.fts_apply(&batch, now)?;
    }
    let gone: Vec<(String, String)> = state.into_keys().filter(|k| !live.contains(k)).collect();
    report.removed = gone.len();
    db.fts_remove(&gone)?;
    Ok(report)
}

/// Sync in the background after a scan (at most one sync at a time).
pub fn spawn_sync(sessions: Vec<SessionMeta>) {
    let Some(db) = attached_db() else {
        return;
    };
    if !is_enabled(&db) || INDEXING.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("session-fts".into())
        .spawn(move || {
            match sync(&db, &sessions, super::load_messages) {
                Ok(r) if r.indexed > 0 || r.removed > 0 => log::info!(
                    "[sessions] search index: {} indexed, {} removed",
                    r.indexed,
                    r.removed
                ),
                Ok(_) => {}
                Err(e) => log::warn!("[sessions] search index sync failed: {e}"),
            }
            INDEXING.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        INDEXING.store(false, Ordering::SeqCst);
    }
}

/// Forget one session (it was deleted).
pub fn remove_session(provider_id: &str, source_path: &str) {
    if let Some(db) = attached_db() {
        let _ = db.fts_remove(&[(provider_id.to_string(), source_path.to_string())]);
    }
}

fn escape_like(term: &str) -> String {
    let mut out = String::with_capacity(term.len() + 2);
    out.push('%');
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// Split a user query into an FTS5 expression (terms of 3+ characters,
/// each as a quoted phrase) and LIKE patterns for shorter terms.
pub fn build_query(query: &str) -> (Option<String>, Vec<String>) {
    let mut phrases = Vec::new();
    let mut like = Vec::new();
    for term in query.split_whitespace() {
        if term.chars().count() >= 3 {
            phrases.push(format!("\"{}\"", term.replace('"', "\"\"")));
        } else {
            like.push(escape_like(term));
        }
    }
    let expr = (!phrases.is_empty()).then(|| phrases.join(" AND "));
    (expr, like)
}

/// Excerpt around the first occurrence of `term` (case-insensitive) with
/// match markers, for LIKE-only queries.
fn excerpt(content: &str, term: &str) -> String {
    let lower = content.to_lowercase();
    let needle = term.to_lowercase();
    let chars: Vec<char> = content.chars().collect();
    let Some(byte_pos) = lower.find(&needle) else {
        return chars.iter().take(SNIPPET_CONTEXT * 2).collect();
    };
    // Lower-casing can change byte lengths; map through char counts.
    let start = lower[..byte_pos].chars().count().min(chars.len());
    let end = (start + needle.chars().count()).min(chars.len());
    let from = start.saturating_sub(SNIPPET_CONTEXT);
    let to = (end + SNIPPET_CONTEXT).min(chars.len());
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    out.extend(&chars[from..start]);
    out.push('\u{1}');
    out.extend(&chars[start..end]);
    out.push('\u{2}');
    out.extend(&chars[end..to]);
    if to < chars.len() {
        out.push('…');
    }
    out
}

/// Search the index; at most `limit` sessions, best first.
pub fn search(db: &Database, query: &str, limit: usize) -> Result<SessionSearchResult, AppError> {
    let status = status(db)?;
    let query = query.trim();
    if !status.enabled || query.is_empty() {
        return Ok(SessionSearchResult {
            hits: Vec::new(),
            status,
        });
    }
    let (expr, like) = build_query(query);
    let rows = db.fts_search(expr.as_deref(), &like, MAX_ROWS)?;
    let state = db.fts_load_state()?;
    let first_short = query.split_whitespace().find(|t| t.chars().count() < 3);

    let mut order: Vec<(String, String)> = Vec::new();
    let mut grouped: HashMap<(String, String), (FtsRawHit, u32)> = HashMap::new();
    for row in rows {
        let key = (row.provider.clone(), row.source_path.clone());
        match grouped.get_mut(&key) {
            Some((_, count)) => *count += 1,
            None => {
                order.push(key.clone());
                grouped.insert(key, (row, 1));
            }
        }
    }
    let hits = order
        .into_iter()
        .take(limit)
        .filter_map(|key| {
            let (row, count) = grouped.remove(&key)?;
            let session_id = state.get(&key).map(|(id, _)| id.clone())?;
            let snippet = match (&expr, first_short) {
                (None, Some(term)) => excerpt(&row.snippet, term),
                _ => row.snippet,
            };
            Some(SessionSearchHit {
                provider_id: row.provider,
                session_id,
                source_path: row.source_path,
                snippet,
                role: row.role,
                message_index: row.msg_index.max(0) as u32,
                match_count: count,
            })
        })
        .collect();
    Ok(SessionSearchResult { hits, status })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;

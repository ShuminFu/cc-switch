//! Persistent session index (CCS-305, PRD FR-1/FR-2/FR-5/FR-8).
//!
//! * `session_index` caches each session's metadata together with the
//!   source file's mtime/size, so unchanged files are not re-parsed on every
//!   `list_sessions` (warm scans only `stat` files).
//! * `session_fts` is an FTS5 (trigram) table over title, cwd and transcript
//!   text for backend content search. Transcript text is masked
//!   ([`super::mask`]) before it is stored and capped per session.
//!
//! The index lives in its own SQLite file next to the app database so it can
//! be deleted at any time; everything degrades to a plain scan without it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::SessionMeta;

/// Maximum transcript characters indexed per session.
const MAX_INDEXED_CHARS: usize = 200_000;

/// File version used to decide whether cached data is still valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub mtime_ns: i64,
    pub size: i64,
}

impl FileStamp {
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
            .unwrap_or(0);
        Some(Self {
            mtime_ns,
            size: meta.len().min(i64::MAX as u64) as i64,
        })
    }
}

/// Stamp for any session source: the file itself, or for `sqlite:` sources
/// the session's last activity (the database file changes for every session).
fn stamp_for_session(meta: &SessionMeta) -> Option<FileStamp> {
    let source = meta.source_path.as_deref()?;
    if source.starts_with("sqlite:") {
        return Some(FileStamp {
            mtime_ns: meta.last_active_at.or(meta.created_at).unwrap_or(0),
            size: -1,
        });
    }
    FileStamp::of(Path::new(source))
}

/// Transcript text of one session, ready to be indexed.
struct ContentRow {
    source_path: String,
    mtime: i64,
    size: i64,
    content: String,
    msg_count: i64,
}

pub struct SessionIndex {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionSearchHit {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    /// Matching excerpt; matches are wrapped in `\u{2}` … `\u{3}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub snippet: Option<String>,
}

impl SessionIndex {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS session_index (
                 source_path TEXT PRIMARY KEY,
                 provider TEXT NOT NULL,
                 session_id TEXT NOT NULL,
                 mtime INTEGER NOT NULL,
                 size INTEGER NOT NULL,
                 title TEXT,
                 cwd TEXT,
                 first_ts INTEGER,
                 last_ts INTEGER,
                 msg_count INTEGER,
                 meta_json TEXT NOT NULL,
                 content_mtime INTEGER,
                 content_size INTEGER,
                 fts_rowid INTEGER
             );
             CREATE INDEX IF NOT EXISTS idx_session_index_provider
                 ON session_index(provider);
             CREATE VIRTUAL TABLE IF NOT EXISTS session_fts USING fts5(
                 source_path UNINDEXED,
                 title,
                 cwd,
                 content,
                 tokenize = 'trigram'
             );",
        )?;
        // Indexes created before fts_rowid existed: add the column and
        // rebuild the content index (its rows cannot be linked otherwise).
        if conn
            .execute("ALTER TABLE session_index ADD COLUMN fts_rowid INTEGER", [])
            .is_ok()
        {
            conn.execute_batch(
                "DELETE FROM session_fts;
                 UPDATE session_index SET content_mtime = NULL, content_size = NULL;",
            )?;
        }
        // `session_fts.source_path` is UNINDEXED, so rows are linked through
        // the FTS rowid (indexed here) to keep deletes and joins O(log n).
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_session_index_fts_rowid ON session_index(fts_rowid)",
            [],
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Cached metadata for `path` if its stamp is unchanged.
    pub fn cached_meta(&self, path: &str, stamp: FileStamp) -> Option<SessionMeta> {
        let conn = self.conn();
        let row: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT mtime, size, meta_json FROM session_index WHERE source_path = ?1",
                params![path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (mtime, size, json) = row?;
        if mtime != stamp.mtime_ns || size != stamp.size {
            return None;
        }
        serde_json::from_str(&json).ok()
    }

    /// Persist the outcome of a provider scan: upsert changed sessions and
    /// drop rows of sessions that no longer exist.
    pub fn record_scan(&self, provider_id: &str, sessions: &[SessionMeta]) -> rusqlite::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut seen = HashSet::new();
        {
            let mut existing = tx.prepare(
                "SELECT mtime, size, meta_json FROM session_index WHERE source_path = ?1",
            )?;
            let mut upsert = tx.prepare(
                "INSERT INTO session_index
                    (source_path, provider, session_id, mtime, size, title, cwd,
                     first_ts, last_ts, meta_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(source_path) DO UPDATE SET
                    provider = excluded.provider,
                    session_id = excluded.session_id,
                    mtime = excluded.mtime,
                    size = excluded.size,
                    title = excluded.title,
                    cwd = excluded.cwd,
                    first_ts = excluded.first_ts,
                    last_ts = excluded.last_ts,
                    meta_json = excluded.meta_json",
            )?;
            for meta in sessions {
                let Some(source) = meta.source_path.as_deref() else {
                    continue;
                };
                seen.insert(source.to_string());
                let Some(stamp) = stamp_for_session(meta) else {
                    continue;
                };
                let json = serde_json::to_string(meta).unwrap_or_default();
                let unchanged = existing
                    .query_row(params![source], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    })
                    .optional()?
                    .is_some_and(|(m, s, j)| m == stamp.mtime_ns && s == stamp.size && j == json);
                if unchanged {
                    continue;
                }
                upsert.execute(params![
                    source,
                    meta.provider_id,
                    meta.session_id,
                    stamp.mtime_ns,
                    stamp.size,
                    meta.title,
                    meta.project_dir,
                    meta.created_at,
                    meta.last_active_at,
                    json,
                ])?;
            }

            let stale: Vec<(String, Option<i64>)> = {
                let mut stmt = tx.prepare(
                    "SELECT source_path, fts_rowid FROM session_index WHERE provider = ?1",
                )?;
                let rows = stmt.query_map(params![provider_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
                })?;
                rows.filter_map(Result::ok)
                    .filter(|(p, _)| !seen.contains(p))
                    .collect()
            };
            for (path, fts_rowid) in stale {
                tx.execute(
                    "DELETE FROM session_index WHERE source_path = ?1",
                    params![path],
                )?;
                if let Some(rowid) = fts_rowid {
                    tx.execute("DELETE FROM session_fts WHERE rowid = ?1", params![rowid])?;
                }
            }
        }
        tx.commit()
    }

    /// Sessions whose transcript text is missing or out of date.
    fn stale_content(&self, limit: usize) -> Vec<(String, String, i64, i64)> {
        let conn = self.conn();
        let Ok(mut stmt) = conn.prepare(
            "SELECT provider, source_path, mtime, size FROM session_index
             WHERE content_mtime IS NULL OR content_mtime != mtime OR content_size != size
             ORDER BY COALESCE(last_ts, first_ts, 0) DESC
             LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    #[cfg(test)]
    fn store_content(
        &self,
        source_path: &str,
        mtime: i64,
        size: i64,
        content: &str,
        msg_count: i64,
    ) -> rusqlite::Result<()> {
        self.store_contents(&[ContentRow {
            source_path: source_path.to_string(),
            mtime,
            size,
            content: content.to_string(),
            msg_count,
        }])
    }

    /// Store transcript text for several sessions in one transaction (one
    /// fsync per batch instead of per session).
    fn store_contents(&self, rows: &[ContentRow]) -> rusqlite::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut select = tx.prepare(
                "SELECT title, cwd, fts_rowid FROM session_index WHERE source_path = ?1",
            )?;
            let mut delete = tx.prepare("DELETE FROM session_fts WHERE rowid = ?1")?;
            let mut insert = tx.prepare(
                "INSERT INTO session_fts (source_path, title, cwd, content) VALUES (?1, ?2, ?3, ?4)",
            )?;
            let mut update = tx.prepare(
                "UPDATE session_index
                 SET content_mtime = ?2, content_size = ?3, msg_count = ?4, fts_rowid = ?5
                 WHERE source_path = ?1",
            )?;
            for row in rows {
                type Existing = (Option<String>, Option<String>, Option<i64>);
                let (title, cwd, old_rowid): Existing = select
                    .query_row(params![row.source_path], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })
                    .optional()?
                    .unwrap_or((None, None, None));
                if let Some(rowid) = old_rowid {
                    delete.execute(params![rowid])?;
                }
                insert.execute(params![row.source_path, title, cwd, row.content])?;
                let rowid = tx.last_insert_rowid();
                update.execute(params![
                    row.source_path,
                    row.mtime,
                    row.size,
                    row.msg_count,
                    rowid
                ])?;
            }
        }
        tx.commit()
    }

    #[cfg(test)]
    pub(crate) fn store_contents_for_bench(
        &self,
        rows: Vec<(String, FileStamp, String)>,
    ) -> rusqlite::Result<()> {
        let rows: Vec<ContentRow> = rows
            .into_iter()
            .map(|(source_path, stamp, content)| ContentRow {
                source_path,
                mtime: stamp.mtime_ns,
                size: stamp.size,
                content,
                msg_count: 1,
            })
            .collect();
        self.store_contents(&rows)
    }

    /// Index transcript text of stale sessions until `budget` is spent.
    /// Returns the number of sessions indexed.
    pub fn refresh_content(&self, budget: Duration) -> usize {
        let started = Instant::now();
        let mut indexed = 0;
        loop {
            let batch = self.stale_content(64);
            if batch.is_empty() {
                break;
            }
            let mut rows = Vec::with_capacity(batch.len());
            let mut out_of_budget = false;
            for (provider, source, mtime, size) in batch {
                let mut msg_count = 0i64;
                let text = match super::provider::provider(&provider)
                    .and_then(|p| p.load_messages(&source))
                {
                    Ok(messages) => {
                        msg_count = messages.len() as i64;
                        let mut text = String::new();
                        for m in &messages {
                            if text.len() >= MAX_INDEXED_CHARS {
                                break;
                            }
                            text.push_str(&m.content);
                            text.push('\n');
                        }
                        let mut end = text.len().min(MAX_INDEXED_CHARS);
                        while !text.is_char_boundary(end) {
                            end -= 1;
                        }
                        text.truncate(end);
                        super::mask::mask_secrets(&text).into_owned()
                    }
                    // Unreadable transcript: index metadata only so it is not
                    // retried on every refresh.
                    Err(_) => String::new(),
                };
                rows.push(ContentRow {
                    source_path: source,
                    mtime,
                    size,
                    content: text,
                    msg_count,
                });
                if started.elapsed() >= budget {
                    out_of_budget = true;
                    break;
                }
            }
            if let Err(e) = self.store_contents(&rows) {
                log::warn!("[sessions] failed to index {} sessions: {e}", rows.len());
                return indexed;
            }
            indexed += rows.len();
            if out_of_budget {
                return indexed;
            }
        }
        indexed
    }

    /// Full-text search over title, cwd and transcript text.
    pub fn search(
        &self,
        query: &str,
        provider_id: Option<&str>,
        limit: usize,
    ) -> rusqlite::Result<Vec<SessionSearchHit>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        let provider = provider_id.filter(|p| !p.is_empty() && *p != "all");
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(SessionSearchHit {
                source_path: r.get(0)?,
                provider_id: r.get(1)?,
                session_id: r.get(2)?,
                snippet: r
                    .get::<_, Option<String>>(3)?
                    .and_then(|text| make_snippet(&text, query)),
            })
        };
        // The trigram tokenizer needs at least three characters; shorter
        // queries fall back to a (slower) substring scan.
        if query.chars().count() >= 3 {
            let phrase = format!("\"{}\"", query.replace('"', "\"\""));
            let mut stmt = conn.prepare(
                "SELECT f.source_path, s.provider, s.session_id,
                        f.content
                 FROM session_fts f
                 JOIN session_index s ON s.fts_rowid = f.rowid
                 WHERE session_fts MATCH ?1 AND (?2 IS NULL OR s.provider = ?2)
                 ORDER BY rank
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![phrase, provider, limit as i64], map_row)?;
            return rows.collect();
        }
        let like = format!(
            "%{}%",
            query
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let mut stmt = conn.prepare(
            // One pass over the FTS table; index rows are looked up through
            // the indexed fts_rowid (CROSS JOIN pins the loop order).
            // Sessions whose content is not indexed yet are matched on
            // title/cwd only.
            "SELECT source_path, provider, session_id, content FROM (
                 SELECT s.source_path, s.provider, s.session_id, f.content,
                        COALESCE(s.last_ts, s.first_ts, 0) AS ts
                 FROM session_fts f CROSS JOIN session_index s
                   ON s.fts_rowid = f.rowid
                 WHERE (?2 IS NULL OR s.provider = ?2)
                   AND (f.title LIKE ?1 ESCAPE '\\' OR f.cwd LIKE ?1 ESCAPE '\\'
                        OR f.content LIKE ?1 ESCAPE '\\')
                 UNION ALL
                 SELECT s.source_path, s.provider, s.session_id, NULL,
                        COALESCE(s.last_ts, s.first_ts, 0) AS ts
                 FROM session_index s
                 WHERE (?2 IS NULL OR s.provider = ?2)
                   AND s.content_mtime IS NULL
                   AND (s.title LIKE ?1 ESCAPE '\\' OR s.cwd LIKE ?1 ESCAPE '\\')
             )
             ORDER BY ts DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![like, provider, limit as i64], map_row)?;
        rows.collect()
    }
}

/// Excerpt of `text` around the first case-insensitive occurrence of
/// `query`, with the match wrapped in `\u{2}` … `\u{3}`.
fn make_snippet(text: &str, query: &str) -> Option<String> {
    const CONTEXT_CHARS: usize = 60;
    let lower_text = text.to_lowercase();
    let lower_query = query.to_lowercase();
    // Lower-casing can change byte lengths for some scripts; only use the
    // position when it maps back onto the original text.
    let start = lower_text.find(&lower_query)?;
    let end = start + lower_query.len();
    if lower_text.len() != text.len()
        || !text.is_char_boundary(start)
        || !text.is_char_boundary(end)
    {
        return None;
    }
    let before: String = text[..start]
        .chars()
        .rev()
        .take(CONTEXT_CHARS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let after: String = text[end..].chars().take(CONTEXT_CHARS).collect();
    let prefix = if before.len() < start { "…" } else { "" };
    let suffix = if after.len() < text.len() - end {
        "…"
    } else {
        ""
    };
    let clean = |s: &str| s.replace(['\n', '\r'], " ");
    Some(format!(
        "{prefix}{}\u{2}{}\u{3}{}{suffix}",
        clean(&before),
        &text[start..end],
        clean(&after)
    ))
}

/// The process-wide index (opened lazily next to the app database).
pub fn global() -> Option<&'static SessionIndex> {
    if cfg!(test) {
        // Unit tests use explicit in-memory indexes, never the user's file.
        return None;
    }
    static INDEX: OnceLock<Option<SessionIndex>> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            let path = crate::config::get_app_config_dir().join("session_index.db");
            match SessionIndex::open(&path) {
                Ok(index) => Some(index),
                Err(e) => {
                    log::warn!(
                        "[sessions] session index unavailable ({}): {e}",
                        path.display()
                    );
                    None
                }
            }
        })
        .as_ref()
}

/// In-memory layer over the persistent metadata cache, so warm scans do not
/// even hit SQLite for unchanged files.
static MEMO: LazyLock<Mutex<HashMap<PathBuf, (FileStamp, SessionMeta)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Parse `path` with `parse`, reusing the cached result while the file's
/// mtime/size are unchanged (incremental scanning keyed on mtime/size).
pub fn cached_parse<F>(path: &Path, parse: F) -> Option<SessionMeta>
where
    F: FnOnce(&Path) -> Option<SessionMeta>,
{
    let Some(stamp) = FileStamp::of(path) else {
        return parse(path);
    };
    if let Some((cached_stamp, meta)) = MEMO.lock().ok().and_then(|memo| memo.get(path).cloned()) {
        if cached_stamp == stamp {
            return Some(meta);
        }
    }
    let from_index = global().and_then(|index| index.cached_meta(&path.to_string_lossy(), stamp));
    let meta = from_index.or_else(|| parse(path))?;
    if let Ok(mut memo) = MEMO.lock() {
        memo.insert(path.to_path_buf(), (stamp, meta.clone()));
    }
    Some(meta)
}

/// Serialises content indexing (background refresh vs. search).
static CONTENT_REFRESH: Mutex<()> = Mutex::new(());

/// Record scan results and refresh transcript text in the background.
pub fn record_scan_results(results: &[super::ProviderScanResult]) {
    let Some(index) = global() else {
        return;
    };
    for result in results.iter().filter(|r| r.error.is_none()) {
        if let Err(e) = index.record_scan(&result.provider_id, &result.sessions) {
            log::warn!(
                "[sessions] failed to update index for {}: {e}",
                result.provider_id
            );
        }
    }
    std::thread::spawn(|| {
        if let Ok(_guard) = CONTENT_REFRESH.try_lock() {
            if let Some(index) = global() {
                let n = index.refresh_content(Duration::from_secs(120));
                if n > 0 {
                    log::debug!("[sessions] indexed transcript text of {n} sessions");
                }
            }
        }
    });
}

/// Backend search: brings the content index up to date (bounded) and queries
/// it. Returns `None` when the index is unavailable.
pub fn search(
    query: &str,
    provider_id: Option<&str>,
    limit: usize,
) -> Option<Vec<SessionSearchHit>> {
    let index = global()?;
    {
        let _guard = CONTENT_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
        index.refresh_content(Duration::from_secs(2));
    }
    match index.search(query, provider_id, limit) {
        Ok(hits) => Some(hits),
        Err(e) => {
            log::warn!("[sessions] search failed: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(provider: &str, id: &str, path: &Path, title: &str) -> SessionMeta {
        SessionMeta {
            provider_id: provider.to_string(),
            session_id: id.to_string(),
            title: Some(title.to_string()),
            summary: None,
            project_dir: Some("/work/project-x".to_string()),
            created_at: Some(1),
            last_active_at: Some(2),
            source_path: Some(path.to_string_lossy().into_owned()),
            resume_command: None,
        }
    }

    #[test]
    fn record_scan_caches_metadata_until_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jsonl");
        std::fs::write(&file, "{}\n").unwrap();
        let index = SessionIndex::open_in_memory().unwrap();
        let m = meta("claude", "s1", &file, "hello world");
        index
            .record_scan("claude", std::slice::from_ref(&m))
            .unwrap();

        let stamp = FileStamp::of(&file).unwrap();
        let cached = index.cached_meta(&file.to_string_lossy(), stamp).unwrap();
        assert_eq!(cached.session_id, "s1");

        std::fs::write(&file, "{}\n{\"more\":1}\n").unwrap();
        let stamp2 = FileStamp::of(&file).unwrap();
        assert!(index.cached_meta(&file.to_string_lossy(), stamp2).is_none());

        // Vanished sessions are dropped for that provider only.
        index.record_scan("claude", &[]).unwrap();
        assert!(index.cached_meta(&file.to_string_lossy(), stamp).is_none());
    }

    #[test]
    fn fts_search_matches_content_title_and_respects_provider_filter() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jsonl");
        let b = dir.path().join("b.jsonl");
        std::fs::write(&a, "x").unwrap();
        std::fs::write(&b, "y").unwrap();
        let index = SessionIndex::open_in_memory().unwrap();
        index
            .record_scan("claude", &[meta("claude", "s1", &a, "refactor parser")])
            .unwrap();
        index
            .record_scan("codex", &[meta("codex", "s2", &b, "其他会话")])
            .unwrap();
        let sa = FileStamp::of(&a).unwrap();
        let sb = FileStamp::of(&b).unwrap();
        index
            .store_content(
                &a.to_string_lossy(),
                sa.mtime_ns,
                sa.size,
                "we fixed the borrow checker error",
                3,
            )
            .unwrap();
        index
            .store_content(
                &b.to_string_lossy(),
                sb.mtime_ns,
                sb.size,
                "数据库迁移失败 then borrow again",
                2,
            )
            .unwrap();

        let hits = index.search("borrow checker", None, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, "s1");
        assert_eq!(
            hits[0].snippet.as_deref(),
            Some("we fixed the \u{2}borrow checker\u{3} error")
        );

        let hits = index.search("borrow", Some("codex"), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, "s2");

        // CJK substring and title matches via trigram.
        assert_eq!(index.search("数据库迁移", None, 10).unwrap().len(), 1);
        assert_eq!(
            index.search("parser", None, 10).unwrap()[0].session_id,
            "s1"
        );
        // Short queries use the substring fallback.
        assert_eq!(index.search("会话", None, 10).unwrap()[0].session_id, "s2");
        // FTS syntax in user input is treated literally.
        assert!(index.search("\" OR *", None, 10).unwrap().is_empty());
    }

    #[test]
    fn stale_content_tracks_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jsonl");
        std::fs::write(&a, "x").unwrap();
        let index = SessionIndex::open_in_memory().unwrap();
        index
            .record_scan("claude", &[meta("claude", "s1", &a, "t")])
            .unwrap();
        assert_eq!(index.stale_content(10).len(), 1);
        let s = FileStamp::of(&a).unwrap();
        index
            .store_content(&a.to_string_lossy(), s.mtime_ns, s.size, "text", 1)
            .unwrap();
        assert!(index.stale_content(10).is_empty());
    }
}

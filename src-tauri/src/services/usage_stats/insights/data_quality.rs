//! Data-quality report for the usage dashboard (USE-F6): unpriced models,
//! dedup hits per source, session sync errors and the last sync per source.

use super::sync_status;
use super::{detail_clause, param_refs, UsageScope};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UnpricedModel {
    pub model: String,
    pub request_count: u64,
    pub total_tokens: u64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SourceDedup {
    pub data_source: String,
    pub total_rows: u64,
    /// Session rows hidden because a proxy row already counted them
    pub superseded_rows: u64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SourceSync {
    /// claude / codex / gemini / opencode
    pub source: String,
    /// Last sync run in this app session (None before the first run)
    pub last_run_at: Option<i64>,
    pub last_success_at: Option<i64>,
    /// Newest `session_log_sync.last_synced_at` for this source (persisted)
    pub last_file_synced_at: Option<i64>,
    pub tracked_files: u64,
    pub imported: u32,
    pub files_scanned: u32,
    pub error_count: u32,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DataQualityReport {
    pub unpriced_models: Vec<UnpricedModel>,
    pub dedup_by_source: Vec<SourceDedup>,
    pub sync_sources: Vec<SourceSync>,
    pub last_proxy_request_at: Option<i64>,
}

pub(crate) const SYNC_SOURCES: [&str; 5] = ["claude", "codex", "gemini", "opencode", "grokbuild"];

/// Which session source a `session_log_sync.file_path` key belongs to.
pub(crate) fn classify_sync_key(key: &str) -> &'static str {
    let lower = key.to_ascii_lowercase().replace('\\', "/");
    if lower.contains("opencode") {
        "opencode"
    } else if lower.contains("/.codex/") || lower.contains("/codex/sessions") {
        "codex"
    } else if lower.contains("/.gemini/") {
        "gemini"
    } else if lower.contains("/.grok/") || lower.ends_with("/updates.jsonl") {
        "grokbuild"
    } else {
        "claude"
    }
}

impl Database {
    pub fn get_usage_data_quality(
        &self,
        scope: &UsageScope,
    ) -> Result<DataQualityReport, AppError> {
        let conn = lock_conn!(self.conn);
        let model_sql = super::super::effective_model_sql("l");

        // Unpriced: successful rows that used tokens but carry no cost
        let d = detail_clause(scope, false);
        let and_or_where = if d.where_clause.is_empty() {
            "WHERE"
        } else {
            "AND"
        };
        let sql = format!(
            "SELECT {model_sql}, COUNT(*),
                    SUM(l.input_tokens + l.output_tokens + l.cache_read_tokens + l.cache_creation_tokens),
                    MAX(l.created_at)
             FROM proxy_request_logs l {join} {where_clause}
             {and_or_where} l.status_code >= 200 AND l.status_code < 300
               AND COALESCE(l.total_cost_nanos, 0) = 0
               AND (l.input_tokens + l.output_tokens + l.cache_read_tokens + l.cache_creation_tokens) > 0
             GROUP BY 1 ORDER BY 2 DESC LIMIT 50",
            join = d.join,
            where_clause = d.where_clause,
        );
        let mut stmt = conn.prepare(&sql)?;
        let refs = param_refs(&d.params);
        let unpriced_models = stmt
            .query_map(refs.as_slice(), |r| {
                Ok(UnpricedModel {
                    model: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    request_count: r.get::<_, i64>(1)?.max(0) as u64,
                    total_tokens: r.get::<_, Option<i64>>(2)?.unwrap_or(0).max(0) as u64,
                    last_seen_at: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        // Dedup per source (superseded rows included on purpose)
        let d = detail_clause(scope, true);
        let sql = format!(
            "SELECT COALESCE(l.data_source, 'proxy'), COUNT(*),
                    SUM(CASE WHEN COALESCE(l.dedup_superseded, 0) = 1 THEN 1 ELSE 0 END)
             FROM proxy_request_logs l {} {} GROUP BY 1 ORDER BY 2 DESC",
            d.join, d.where_clause
        );
        let mut stmt = conn.prepare(&sql)?;
        let refs = param_refs(&d.params);
        let dedup_by_source = stmt
            .query_map(refs.as_slice(), |r| {
                Ok(SourceDedup {
                    data_source: r.get(0)?,
                    total_rows: r.get::<_, i64>(1)?.max(0) as u64,
                    superseded_rows: r.get::<_, Option<i64>>(2)?.unwrap_or(0).max(0) as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        // Persisted sync state per source
        let mut persisted: std::collections::BTreeMap<&'static str, (u64, Option<i64>)> =
            Default::default();
        let mut stmt = conn.prepare("SELECT file_path, last_synced_at FROM session_log_sync")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (key, synced) = row?;
            let e = persisted.entry(classify_sync_key(&key)).or_default();
            e.0 += 1;
            e.1 = Some(e.1.map_or(synced, |v| v.max(synced)));
        }
        drop(stmt);

        let last_proxy_request_at: Option<i64> = conn.query_row(
            "SELECT MAX(created_at) FROM proxy_request_logs
             WHERE COALESCE(data_source, 'proxy') = 'proxy'",
            [],
            |r| r.get(0),
        )?;

        let live = sync_status::snapshot();
        let sync_sources = SYNC_SOURCES
            .iter()
            .map(|source| {
                let status = live.get(*source);
                let (tracked, last_file) = persisted.get(source).copied().unwrap_or_default();
                SourceSync {
                    source: source.to_string(),
                    last_run_at: status.map(|s| s.last_run_at),
                    last_success_at: status.and_then(|s| s.last_success_at),
                    last_file_synced_at: last_file,
                    tracked_files: tracked,
                    imported: status.map_or(0, |s| s.imported),
                    files_scanned: status.map_or(0, |s| s.files_scanned),
                    error_count: status.map_or(0, |s| s.error_count),
                    errors: status.map(|s| s.errors.clone()).unwrap_or_default(),
                }
            })
            .collect();

        Ok(DataQualityReport {
            unpriced_models,
            dedup_by_source,
            sync_sources,
            last_proxy_request_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(
        conn: &rusqlite::Connection,
        id: &str,
        model: &str,
        source: &str,
        cost: &str,
        superseded: i64,
        status: i64,
    ) {
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd, latency_ms, status_code,
                created_at, data_source, dedup_superseded)
             VALUES (?1, 'p', 'claude', ?2, 100, 10, ?3, 1, ?6, ?7, ?4, ?5)",
            rusqlite::params![
                id,
                model,
                cost,
                source,
                superseded,
                status,
                chrono::Utc::now().timestamp()
            ],
        )
        .unwrap();
    }

    #[test]
    fn report_finds_unpriced_models_dedup_hits_and_sync_state() {
        let db = Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            insert(&conn, "a", "priced", "proxy", "0.1", 0, 200);
            insert(&conn, "b", "mystery", "proxy", "0", 0, 200);
            insert(&conn, "c", "mystery", "session_log", "0", 0, 200);
            insert(&conn, "d", "mystery", "session_log", "0", 1, 200);
            insert(&conn, "e", "broken", "proxy", "0", 0, 500);
            conn.execute_batch(
                "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                 VALUES ('/h/.claude/projects/x/a.jsonl', 1, 1, 50),
                        ('/h/.claude/projects/x/b.jsonl', 1, 1, 70),
                        ('/h/.codex/sessions/2026/r.jsonl', 1, 1, 60),
                        ('/h/.local/share/opencode/opencode.db:ses_1', 1, 0, 90);",
            )
            .unwrap();
        }
        let r = db.get_usage_data_quality(&UsageScope::default()).unwrap();

        assert_eq!(
            r.unpriced_models.len(),
            1,
            "errors and superseded rows excluded"
        );
        assert_eq!(r.unpriced_models[0].model, "mystery");
        assert_eq!(r.unpriced_models[0].request_count, 2);

        let session = r
            .dedup_by_source
            .iter()
            .find(|s| s.data_source == "session_log")
            .unwrap();
        assert_eq!((session.total_rows, session.superseded_rows), (2, 1));

        let claude = r
            .sync_sources
            .iter()
            .find(|s| s.source == "claude")
            .unwrap();
        assert_eq!(claude.tracked_files, 2);
        assert_eq!(claude.last_file_synced_at, Some(70));
        let opencode = r
            .sync_sources
            .iter()
            .find(|s| s.source == "opencode")
            .unwrap();
        assert_eq!(opencode.last_file_synced_at, Some(90));
        let gemini = r
            .sync_sources
            .iter()
            .find(|s| s.source == "gemini")
            .unwrap();
        assert_eq!(gemini.tracked_files, 0);
        assert!(r.last_proxy_request_at.is_some());
    }

    #[test]
    fn sync_keys_are_classified_by_source() {
        assert_eq!(
            classify_sync_key("C:\\Users\\u\\.codex\\sessions\\a.jsonl"),
            "codex"
        );
        assert_eq!(
            classify_sync_key("/home/u/.gemini/tmp/h/chats/s.json"),
            "gemini"
        );
        assert_eq!(classify_sync_key("/x/opencode.db"), "opencode");
        assert_eq!(
            classify_sync_key("C:\\Users\\a\\.grok\\sessions\\p\\s\\updates.jsonl"),
            "grokbuild"
        );
        assert_eq!(
            classify_sync_key("/home/u/.claude/projects/p/s.jsonl"),
            "claude"
        );
    }
}

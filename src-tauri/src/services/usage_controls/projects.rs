//! Per-project cost attribution (CO-04).
//!
//! Proxied requests are tagged with the app's active project profile
//! (`current_profile_id_<app>`). Claude session-log rows carry the session's
//! working directory instead (`cwd:<path>`). Detail rows keep the tag in
//! `proxy_request_logs.project_id`; daily rollups keep it in their key.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::usage_stats::{effective_usage_log_filter, folded_app_type_sql};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Prefix of project ids derived from a session working directory.
pub const CWD_PREFIX: &str = "cwd:";

/// Active project profile id for `app` (None when no project is active).
pub fn active_project_on_conn(conn: &Connection, app: &str) -> Option<String> {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        [format!("current_profile_id_{app}")],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .filter(|id| !id.trim().is_empty())
}

/// Project id for a session working directory.
pub fn project_id_for_cwd(cwd: &str) -> Option<String> {
    let cwd = cwd.trim();
    (!cwd.is_empty()).then(|| format!("{CWD_PREFIX}{cwd}"))
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStats {
    /// '' = requests made without an active project.
    pub project_id: String,
    /// Profile name, the last path segment of a cwd, or '' when unknown.
    pub project_name: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub request_count: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub total_tokens: u64,
    pub total_cost: f64,
}

fn display_name(conn: &Connection, project_id: &str) -> String {
    if let Some(path) = project_id.strip_prefix(CWD_PREFIX) {
        return path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(path)
            .to_string();
    }
    if project_id.is_empty() {
        return String::new();
    }
    conn.query_row(
        "SELECT name FROM profiles WHERE id = ?1",
        [project_id],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_else(|| project_id.to_string())
}

impl Database {
    /// Usage grouped by project for `[start, end]` (unix seconds), optionally
    /// for one app. Detail rows are filtered by timestamp; rollup days are
    /// included when they lie fully inside the range (same rule as the
    /// dashboard summary).
    pub fn get_project_stats(
        &self,
        start_date: Option<i64>,
        end_date: Option<i64>,
        app_type: Option<&str>,
    ) -> Result<Vec<ProjectStats>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut detail = vec![effective_usage_log_filter("l")];
        let mut dparams: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(s) = start_date {
            detail.push("l.created_at >= ?".into());
            dparams.push(Box::new(s));
        }
        if let Some(e) = end_date {
            detail.push("l.created_at <= ?".into());
            dparams.push(Box::new(e));
        }
        let mut rollup = vec!["1 = 1".to_string()];
        let mut rparams: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let (first_day, last_day) = super::export::full_rollup_days(start_date, end_date);
        if let Some(d) = first_day {
            rollup.push("r.date >= ?".into());
            rparams.push(Box::new(d));
        }
        if let Some(d) = last_day {
            rollup.push("r.date <= ?".into());
            rparams.push(Box::new(d));
        }
        if let Some(app) = app_type {
            detail.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
            dparams.push(Box::new(app.to_string()));
            rollup.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
            rparams.push(Box::new(app.to_string()));
        }
        let sql = format!(
            "SELECT pj, SUM(n), SUM(tokens), SUM(cost) FROM (
                SELECT COALESCE(l.project_id, '') AS pj, COUNT(*) AS n,
                       COALESCE(SUM(l.input_tokens + l.output_tokens
                           + l.cache_read_tokens + l.cache_creation_tokens), 0) AS tokens,
                       COALESCE(SUM(CAST(l.total_cost_usd AS REAL)), 0) AS cost
                  FROM proxy_request_logs l WHERE {} GROUP BY pj
                UNION ALL
                SELECT r.project_id, SUM(r.request_count),
                       COALESCE(SUM(r.input_tokens + r.output_tokens
                           + r.cache_read_tokens + r.cache_creation_tokens), 0),
                       COALESCE(SUM(CAST(r.total_cost_usd AS REAL)), 0)
                  FROM usage_daily_rollups r WHERE {} GROUP BY r.project_id
            ) GROUP BY pj ORDER BY SUM(cost) DESC, SUM(n) DESC",
            detail.join(" AND "),
            rollup.join(" AND ")
        );
        dparams.extend(rparams);
        let refs: Vec<&dyn rusqlite::ToSql> = dparams.iter().map(|p| p.as_ref()).collect();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(refs.as_slice(), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, f64>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter(|(_, n, _, _)| *n > 0)
            .map(|(project_id, n, tokens, cost)| ProjectStats {
                project_name: display_name(&conn, &project_id),
                project_id,
                request_count: n.max(0) as u64,
                total_tokens: tokens.max(0) as u64,
                total_cost: cost,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::usage::logger::{RequestLog, UsageLogger};
    use crate::proxy::usage::parser::TokenUsage;

    fn log(id: &str) -> RequestLog {
        RequestLog {
            request_id: id.into(),
            provider_id: "p1".into(),
            app_type: "claude".into(),
            model: "m".into(),
            request_model: "m".into(),
            pricing_model: "m".into(),
            usage: TokenUsage {
                input_tokens: 10,
                output_tokens: 5,
                cache_read_tokens: 0,
                cache_creation_tokens: 0,
                model: None,
                message_id: None,
            },
            cost: None,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".into(),
            extras: Default::default(),
        }
    }

    #[test]
    fn proxy_logs_are_tagged_with_the_active_project() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_profile(&crate::database::Profile {
            id: "proj-a".into(),
            name: "Website".into(),
            payload: Default::default(),
            sort_order: None,
            created_at: None,
            updated_at: None,
        })?;
        let logger = UsageLogger::new(&db);
        logger.log_request(&log("before"))?;
        db.set_current_profile_id("claude", Some("proj-a"))?;
        logger.log_request(&log("during"))?;
        logger.log_request(&log("during-2"))?;

        let stats = db.get_project_stats(None, None, None)?;
        assert_eq!(stats.len(), 2);
        let website = stats.iter().find(|s| s.project_id == "proj-a").unwrap();
        assert_eq!(website.project_name, "Website");
        assert_eq!(website.request_count, 2);
        assert_eq!(website.total_tokens, 30);
        let none = stats.iter().find(|s| s.project_id.is_empty()).unwrap();
        assert_eq!(none.request_count, 1);
        // Another app has its own active project.
        assert_eq!(db.get_project_stats(None, None, Some("codex"))?.len(), 0);
        Ok(())
    }

    #[test]
    fn rollups_keep_the_project_dimension() -> Result<(), AppError> {
        let db = Database::memory()?;
        let old = chrono::Utc::now().timestamp() - 40 * 86400;
        {
            let conn = db.conn.lock().unwrap();
            for (id, project, cost) in [
                ("a", Some("proj-a"), "1.0"),
                ("b", None, "2.0"),
                ("c", Some("cwd:/src/app"), "4.0"),
            ] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        total_cost_usd, latency_ms, status_code, created_at, project_id)
                     VALUES (?1, 'p1', 'claude', 'm', ?2, 1, 200, ?3, ?4)",
                    rusqlite::params![id, cost, old, project],
                )?;
            }
        }
        assert_eq!(db.rollup_and_prune(30)?, 3);
        let stats = db.get_project_stats(None, None, None)?;
        let by_id = |id: &str| {
            stats
                .iter()
                .find(|s| s.project_id == id)
                .unwrap()
                .total_cost
        };
        assert!((by_id("proj-a") - 1.0).abs() < 1e-9);
        assert!((by_id("") - 2.0).abs() < 1e-9);
        assert!((by_id("cwd:/src/app") - 4.0).abs() < 1e-9);
        let cwd = stats
            .iter()
            .find(|s| s.project_id == "cwd:/src/app")
            .unwrap();
        assert_eq!(cwd.project_name, "app");
        Ok(())
    }
}

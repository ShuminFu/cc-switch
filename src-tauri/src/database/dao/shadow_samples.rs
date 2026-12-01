//! Persisted shadow comparison samples (CCS-1310).
//!
//! Every mirrored request (and every mirror that was skipped) is one row of
//! `shadow_samples`, written by the proxy's batched writer. The comparison
//! report aggregates them in SQL, so a long A/B experiment survives a
//! restart. Retention keeps the newest [`MAX_SAMPLES_PER_CANDIDATE`] rows of
//! each (app, candidate) and nothing older than [`MAX_SAMPLE_AGE_DAYS`].

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::proxy::routing::shadow::{CandidateReport, ShadowSample, RECENT};
use rusqlite::{params, Connection};

/// Newest samples kept per (app, candidate).
pub const MAX_SAMPLES_PER_CANDIDATE: i64 = 5_000;
/// Samples older than this are pruned.
pub const MAX_SAMPLE_AGE_DAYS: i64 = 90;

/// One row to store: a finished mirror (`sample`) or a skipped one.
#[derive(Debug, Clone)]
pub struct ShadowRow {
    pub app_type: String,
    pub candidate_id: String,
    /// `None`: the mirror was skipped (candidate at its limits, too many in
    /// flight).
    pub sample: Option<ShadowSample>,
    /// Epoch ms (of the sample, or of the skip).
    pub at: i64,
}

/// Inserts `row` on `conn` (the writer's transaction).
pub(crate) fn insert_shadow_row(conn: &Connection, row: &ShadowRow) -> rusqlite::Result<()> {
    match &row.sample {
        Some(s) => conn.execute(
            "INSERT INTO shadow_samples (app_type, candidate_id, primary_provider_id, at,
                primary_latency_ms, shadow_latency_ms, status, error, skipped,
                primary_cost_usd, shadow_cost_usd, similarity, streaming)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?12)",
            params![
                row.app_type,
                row.candidate_id,
                s.primary_provider_id,
                s.at,
                s.primary_latency_ms as i64,
                s.shadow_latency_ms as i64,
                s.status.map(i64::from),
                s.error,
                s.primary_cost_usd,
                s.shadow_cost_usd,
                s.similarity,
                s.streaming,
            ],
        )?,
        None => conn.execute(
            "INSERT INTO shadow_samples (app_type, candidate_id, at, skipped)
             VALUES (?1, ?2, ?3, 1)",
            params![row.app_type, row.candidate_id, row.at],
        )?,
    };
    Ok(())
}

/// Drops `app`'s samples of `candidate`, or all of the app's (`None`).
pub(crate) fn delete_shadow_rows(
    conn: &Connection,
    app: &str,
    candidate: Option<&str>,
) -> rusqlite::Result<usize> {
    match candidate {
        Some(c) => conn.execute(
            "DELETE FROM shadow_samples WHERE app_type = ?1 AND candidate_id = ?2",
            params![app, c],
        ),
        None => conn.execute("DELETE FROM shadow_samples WHERE app_type = ?1", [app]),
    }
}

/// Applies the retention: samples older than `max_age_ms` before `now_ms`
/// and all but the newest `keep` per (app, candidate) are deleted.
pub(crate) fn prune_shadow_rows(
    conn: &Connection,
    now_ms: i64,
    max_age_ms: i64,
    keep: i64,
) -> rusqlite::Result<usize> {
    let mut deleted = conn.execute(
        "DELETE FROM shadow_samples WHERE at < ?1",
        [now_ms - max_age_ms],
    )?;
    let groups: Vec<(String, String)> = conn
        .prepare(
            "SELECT app_type, candidate_id FROM shadow_samples
             GROUP BY app_type, candidate_id HAVING COUNT(*) > ?1",
        )?
        .query_map([keep], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (app, candidate) in groups {
        deleted += conn.execute(
            "DELETE FROM shadow_samples
             WHERE app_type = ?1 AND candidate_id = ?2 AND id NOT IN (
                SELECT id FROM shadow_samples WHERE app_type = ?1 AND candidate_id = ?2
                ORDER BY id DESC LIMIT ?3)",
            params![app, candidate, keep],
        )?;
    }
    Ok(deleted)
}

fn sample_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<ShadowSample> {
    Ok(ShadowSample {
        at: row.get(0)?,
        primary_provider_id: row.get(1)?,
        primary_latency_ms: row.get::<_, i64>(2)?.max(0) as u64,
        shadow_latency_ms: row.get::<_, i64>(3)?.max(0) as u64,
        status: row.get::<_, Option<i64>>(4)?.map(|s| s as u16),
        error: row.get(5)?,
        primary_cost_usd: row.get(6)?,
        shadow_cost_usd: row.get(7)?,
        similarity: row.get(8)?,
        streaming: row.get::<_, i64>(9)? != 0,
    })
}

const SAMPLE_COLUMNS: &str = "at, primary_provider_id, primary_latency_ms, shadow_latency_ms,
    status, error, primary_cost_usd, shadow_cost_usd, similarity, streaming";

impl Database {
    /// The comparison report of `app` from the stored samples, by
    /// candidate.
    pub fn shadow_report(&self, app: &str) -> Result<Vec<CandidateReport>, AppError> {
        let conn = self.read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT candidate_id,
                SUM(skipped = 0),
                SUM(skipped = 0 AND error IS NOT NULL),
                SUM(skipped),
                AVG(CASE WHEN skipped = 0 AND error IS NULL THEN primary_latency_ms END),
                AVG(CASE WHEN skipped = 0 AND error IS NULL THEN shadow_latency_ms END),
                COALESCE(SUM(CASE WHEN primary_cost_usd IS NOT NULL
                    AND shadow_cost_usd IS NOT NULL THEN primary_cost_usd END), 0),
                COALESCE(SUM(CASE WHEN primary_cost_usd IS NOT NULL
                    AND shadow_cost_usd IS NOT NULL THEN shadow_cost_usd END), 0),
                SUM(primary_cost_usd IS NOT NULL AND shadow_cost_usd IS NOT NULL),
                AVG(similarity)
             FROM shadow_samples WHERE app_type = ?1
             GROUP BY candidate_id ORDER BY candidate_id",
        )?;
        let mut reports: Vec<CandidateReport> = stmt
            .query_map([app], |r| {
                Ok(CandidateReport {
                    provider_id: r.get(0)?,
                    samples: r.get::<_, i64>(1)?.max(0) as u64,
                    errors: r.get::<_, i64>(2)?.max(0) as u64,
                    skipped: r.get::<_, i64>(3)?.max(0) as u64,
                    avg_primary_latency_ms: r.get(4)?,
                    avg_shadow_latency_ms: r.get(5)?,
                    primary_cost_usd: r.get(6)?,
                    shadow_cost_usd: r.get(7)?,
                    costed_samples: r.get::<_, i64>(8)?.max(0) as u64,
                    avg_similarity: r.get(9)?,
                    recent: Vec::new(),
                })
            })?
            .collect::<Result<_, _>>()?;
        let mut recent = conn.prepare(&format!(
            "SELECT {SAMPLE_COLUMNS} FROM shadow_samples
             WHERE app_type = ?1 AND candidate_id = ?2 AND skipped = 0
             ORDER BY id DESC LIMIT ?3"
        ))?;
        for report in &mut reports {
            report.recent = recent
                .query_map(params![app, report.provider_id, RECENT as i64], sample_of)?
                .collect::<Result<_, _>>()?;
        }
        Ok(reports)
    }

    /// Forgets `app`'s samples (of one candidate, or all).
    pub fn clear_shadow_samples(&self, app: &str, candidate: Option<&str>) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        delete_shadow_rows(&conn, app, candidate)?;
        Ok(())
    }

    /// Applies the retention ([`MAX_SAMPLES_PER_CANDIDATE`],
    /// [`MAX_SAMPLE_AGE_DAYS`]); returns the number of deleted samples.
    pub fn prune_shadow_samples(&self) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        Ok(prune_shadow_rows(
            &conn,
            chrono::Utc::now().timestamp_millis(),
            MAX_SAMPLE_AGE_DAYS * 86_400_000,
            MAX_SAMPLES_PER_CANDIDATE,
        )?)
    }

    /// Writes `app`'s samples as CSV (oldest first); returns the row count.
    pub fn export_shadow_samples_csv(
        &self,
        app: &str,
        out: &mut dyn std::io::Write,
    ) -> Result<u64, AppError> {
        let conn = self.read_conn()?;
        let io = |e: std::io::Error| AppError::Message(format!("CSV write failed: {e}"));
        writeln!(
            out,
            "at,candidate,primary,skipped,streaming,status,error,primaryLatencyMs,\
             shadowLatencyMs,primaryCostUsd,shadowCostUsd,similarity"
        )
        .map_err(io)?;
        let mut stmt = conn.prepare(
            "SELECT at, candidate_id, primary_provider_id, skipped, streaming, status, error,
                    primary_latency_ms, shadow_latency_ms, primary_cost_usd, shadow_cost_usd,
                    similarity
             FROM shadow_samples WHERE app_type = ?1 ORDER BY id",
        )?;
        let mut rows = stmt.query([app])?;
        let mut count = 0u64;
        let opt = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        while let Some(r) = rows.next()? {
            let at: i64 = r.get(0)?;
            let when = chrono::DateTime::from_timestamp_millis(at)
                .map(|t| t.to_rfc3339())
                .unwrap_or_default();
            let status: Option<i64> = r.get(5)?;
            let error: Option<String> = r.get(6)?;
            writeln!(
                out,
                "{},{},{},{},{},{},{},{},{},{},{},{}",
                csv_field(&when),
                csv_field(&r.get::<_, String>(1)?),
                csv_field(&r.get::<_, String>(2)?),
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                status.map(|s| s.to_string()).unwrap_or_default(),
                csv_field(error.as_deref().unwrap_or("")),
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                opt(r.get(9)?),
                opt(r.get(10)?),
                opt(r.get(11)?),
            )
            .map_err(io)?;
            count += 1;
        }
        Ok(count)
    }
}

/// A CSV field, quoted when needed; a leading formula character is
/// neutralized so spreadsheets do not evaluate it.
fn csv_field(value: &str) -> String {
    let value = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: i64, latency: u64, error: Option<&str>) -> ShadowSample {
        ShadowSample {
            at,
            primary_provider_id: "a".into(),
            primary_latency_ms: 100,
            shadow_latency_ms: latency,
            status: Some(if error.is_some() { 500 } else { 200 }),
            error: error.map(str::to_string),
            primary_cost_usd: Some(0.01),
            shadow_cost_usd: Some(0.02),
            similarity: error.is_none().then_some(0.5),
            streaming: false,
        }
    }

    fn row(app: &str, candidate: &str, sample: Option<ShadowSample>, at: i64) -> ShadowRow {
        ShadowRow {
            app_type: app.into(),
            candidate_id: candidate.into(),
            sample,
            at,
        }
    }

    /// CCS-1310 AC: samples written through the proxy's batched writer are
    /// reported from SQL — after the in-memory store is gone, and from a
    /// fresh connection to the same database file (a restart).
    #[tokio::test]
    async fn report_survives_a_restart() -> Result<(), AppError> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shadow.db");
        let now = chrono::Utc::now().timestamp_millis();
        {
            let db = std::sync::Arc::new(Database::memory()?);
            let writer = crate::proxy::usage::writer::DbWriter::spawn(db.clone());
            writer.shadow_sample(row("claude", "b", Some(sample(now, 200, None)), now));
            writer.shadow_sample(row("claude", "b", Some(sample(now, 400, None)), now));
            writer.shadow_sample(row(
                "claude",
                "b",
                Some(sample(now, 0, Some("HTTP 500"))),
                now,
            ));
            writer.shadow_sample(row("claude", "b", None, now));
            writer.shadow_sample(row("codex", "c", Some(sample(now, 1, None)), now));
            writer.flush().await;
            let conn = lock_conn!(db.conn);
            conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
        }
        // A new connection: nothing of the previous process is in memory.
        let conn = Connection::open(&path)?;
        let db = Database::memory()?;
        *lock_conn!(db.conn) = conn;
        let report = db.shadow_report("claude")?;
        assert_eq!(report.len(), 1);
        let b = &report[0];
        assert_eq!(b.provider_id, "b");
        assert_eq!((b.samples, b.errors, b.skipped), (3, 1, 1));
        assert_eq!(b.avg_shadow_latency_ms, Some(300.0));
        assert_eq!(b.avg_primary_latency_ms, Some(100.0));
        assert_eq!(b.avg_similarity, Some(0.5));
        assert_eq!(b.costed_samples, 3);
        assert!((b.shadow_cost_usd - 0.06).abs() < 1e-9);
        assert_eq!(b.recent.len(), 3);
        assert_eq!(b.recent[0].error.as_deref(), Some("HTTP 500"));

        let mut csv = Vec::new();
        assert_eq!(db.export_shadow_samples_csv("claude", &mut csv)?, 4);
        let csv = String::from_utf8(csv).unwrap();
        assert!(csv.starts_with("at,candidate,primary,skipped"), "{csv}");
        assert!(csv.contains(",HTTP 500,"), "{csv}");

        db.clear_shadow_samples("claude", Some("b"))?;
        assert!(db.shadow_report("claude")?.is_empty());
        assert_eq!(db.shadow_report("codex")?.len(), 1);
        Ok(())
    }

    /// CCS-1310 AC: retention drops samples past the age limit and keeps
    /// only the newest ones of each candidate.
    #[test]
    fn retention_prunes_old_samples() -> Result<(), AppError> {
        let db = Database::memory()?;
        let now = chrono::Utc::now().timestamp_millis();
        let day = 86_400_000;
        {
            let conn = lock_conn!(db.conn);
            insert_shadow_row(
                &conn,
                &row("claude", "b", Some(sample(now - 100 * day, 9, None)), 0),
            )?;
            for i in 0..10 {
                insert_shadow_row(
                    &conn,
                    &row("claude", "b", Some(sample(now - i, i as u64, None)), 0),
                )?;
            }
            insert_shadow_row(&conn, &row("claude", "c", Some(sample(now, 1, None)), 0))?;
            let deleted = prune_shadow_rows(&conn, now, MAX_SAMPLE_AGE_DAYS * day, 4)?;
            assert_eq!(deleted, 1 + 6);
        }
        let report = db.shadow_report("claude")?;
        let b = report.iter().find(|r| r.provider_id == "b").unwrap();
        assert_eq!(b.samples, 4);
        // The four inserted last (latencies 6 to 9) are kept.
        assert_eq!(b.recent[0].shadow_latency_ms, 9);
        assert_eq!(
            report
                .iter()
                .find(|r| r.provider_id == "c")
                .unwrap()
                .samples,
            1
        );
        assert_eq!(db.prune_shadow_samples()?, 0);
        Ok(())
    }

    #[test]
    fn csv_fields_are_escaped() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("=cmd"), "'=cmd");
    }
}

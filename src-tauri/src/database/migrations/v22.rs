//! v21 -> v22 (TS-01).

use crate::database::Database;
use crate::error::AppError;
use rusqlite::{params, Connection};

impl Database {
    /// v21 -> v22 (NX-04, REF-02 phase 2): drop the legacy `enabled_<app>`
    /// columns of `mcp_servers` and `skills`. `resource_app_enablement` is
    /// the only source of truth from now on.
    ///
    /// Resources that have no enablement rows yet (written by a pre-v17 code
    /// path or restored from an old backup) first get rows from their legacy
    /// columns, so nothing is lost. Then each table is rebuilt without the
    /// columns (SQLite table-rebuild pattern; runs inside the migration
    /// SAVEPOINT). Idempotent: a table without legacy columns is left alone.
    pub(crate) fn migrate_v21_to_v22(conn: &Connection) -> Result<(), AppError> {
        use crate::database::schema::{MCP_SERVERS_COLUMNS, SKILLS_COLUMNS};

        Self::create_enablement_table(conn)?;
        for (table, resource_type, columns_ddl) in [
            ("mcp_servers", "mcp", MCP_SERVERS_COLUMNS),
            ("skills", "skill", SKILLS_COLUMNS),
        ] {
            if !Self::table_exists(conn, table)? {
                continue;
            }
            let existing = Self::table_columns(conn, table)?;
            let legacy: Vec<&String> = existing
                .iter()
                .filter(|c| c.starts_with("enabled_"))
                .collect();
            if legacy.is_empty() {
                continue;
            }
            let db_err = |e: rusqlite::Error| AppError::Database(format!("migrate {table}: {e}"));

            // 1. Backfill resources without any enablement row.
            conn.execute_batch(&format!(
                "DROP TABLE IF EXISTS temp.nx04_missing;
                 CREATE TEMP TABLE nx04_missing AS
                     SELECT id FROM {table} WHERE id NOT IN (
                         SELECT resource_id FROM resource_app_enablement
                         WHERE resource_type = '{resource_type}'
                     );"
            ))
            .map_err(db_err)?;
            for app in crate::app_config::AppType::all() {
                let column = format!("enabled_{}", app.as_str().replace('-', "_"));
                if !existing.iter().any(|c| c.eq_ignore_ascii_case(&column)) {
                    continue;
                }
                conn.execute(
                    &format!(
                        "INSERT OR IGNORE INTO resource_app_enablement
                             (resource_type, resource_id, app, enabled)
                         SELECT ?1, id, ?2, CASE WHEN {column} THEN 1 ELSE 0 END
                         FROM {table} WHERE id IN (SELECT id FROM temp.nx04_missing)"
                    ),
                    params![resource_type, app.as_str()],
                )
                .map_err(db_err)?;
            }
            conn.execute_batch("DROP TABLE temp.nx04_missing;")
                .map_err(db_err)?;

            // 2. Rebuild the table without the legacy columns, copying every
            //    column the new layout shares with the old one.
            let rebuilt = format!("{table}__nx04");
            conn.execute_batch(&format!(
                "DROP TABLE IF EXISTS {rebuilt};
                 CREATE TABLE {rebuilt} ({columns_ddl});"
            ))
            .map_err(db_err)?;
            let shared: Vec<String> = Self::table_columns(conn, &rebuilt)?
                .into_iter()
                .filter(|c| existing.iter().any(|e| e.eq_ignore_ascii_case(c)))
                .collect();
            let shared = shared.join(", ");
            conn.execute_batch(&format!(
                "INSERT INTO {rebuilt} ({shared}) SELECT {shared} FROM {table};
                 DROP TABLE {table};
                 ALTER TABLE {rebuilt} RENAME TO {table};"
            ))
            .map_err(db_err)?;
            log::info!(
                "v22: dropped {} legacy enablement column(s) from {table}",
                legacy.len()
            );
        }
        Ok(())
    }
}

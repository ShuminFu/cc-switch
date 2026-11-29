//! Per-app enablement of MCP servers and skills (REF-02).
//!
//! `resource_app_enablement` holds one row per (resource, app) that is
//! enabled, so supporting a new app needs no schema migration. The legacy
//! `enabled_<app>` columns are still written for one release so that a
//! restored pre-v17 backup / downgrade keeps working, and are used as a
//! fallback for rows written by code paths that predate the table.

use std::collections::HashMap;

use rusqlite::{params, Connection};

use crate::app_config::AppType;
use crate::error::AppError;

pub(crate) const RESOURCE_MCP: &str = "mcp";
pub(crate) const RESOURCE_SKILL: &str = "skill";

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

/// `resource_id -> enabled app ids` for one resource type. A resource with
/// rows but no enabled app maps to an empty list; a resource without rows is
/// absent (callers then fall back to the legacy columns).
pub(crate) fn load(
    conn: &Connection,
    resource_type: &str,
) -> Result<HashMap<String, Vec<String>>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT resource_id, app, enabled FROM resource_app_enablement
             WHERE resource_type = ?1",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![resource_type], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .map_err(db_err)?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let (id, app, enabled) = row.map_err(db_err)?;
        let entry = map.entry(id).or_default();
        if enabled {
            entry.push(app);
        }
    }
    Ok(map)
}

/// Replace the enablement rows of one resource. Every known app gets a row
/// (enabled 0/1) so "explicitly disabled everywhere" is distinguishable from
/// "no rows yet".
pub(crate) fn store(
    conn: &Connection,
    resource_type: &str,
    resource_id: &str,
    is_enabled: impl Fn(&AppType) -> bool,
) -> Result<(), AppError> {
    delete(conn, resource_type, resource_id)?;
    let mut stmt = conn
        .prepare(
            "INSERT INTO resource_app_enablement (resource_type, resource_id, app, enabled)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .map_err(db_err)?;
    for app in AppType::all() {
        stmt.execute(params![
            resource_type,
            resource_id,
            app.as_str(),
            is_enabled(&app)
        ])
        .map_err(db_err)?;
    }
    Ok(())
}

pub(crate) fn delete(
    conn: &Connection,
    resource_type: &str,
    resource_id: &str,
) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM resource_app_enablement WHERE resource_type = ?1 AND resource_id = ?2",
        params![resource_type, resource_id],
    )
    .map_err(db_err)?;
    Ok(())
}

pub(crate) fn delete_all(conn: &Connection, resource_type: &str) -> Result<(), AppError> {
    conn.execute(
        "DELETE FROM resource_app_enablement WHERE resource_type = ?1",
        params![resource_type],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Apply table rows to an enablement struct through `set`. Unknown app ids
/// (e.g. written by a newer version) are ignored.
pub(crate) fn apply(apps: &[String], mut set: impl FnMut(&AppType, bool)) {
    for app in AppType::all() {
        set(&app, false);
    }
    for id in apps {
        if let Ok(app) = id.parse::<AppType>() {
            set(&app, true);
        }
    }
}

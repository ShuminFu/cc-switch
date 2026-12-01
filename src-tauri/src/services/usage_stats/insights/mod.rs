//! Usage insights built on top of the usage statistics tables (USE-F1..F7).
//!
//! Lives under `usage_stats` so it can reuse the private SQL helpers there
//! (filters, provider-name resolution, rollup date bounds) and stays in step
//! with the dashboard's numbers. Every money sum goes through the integer
//! `total_cost_nanos` column.

use super::{
    compute_rollup_date_bounds, effective_usage_log_filter, folded_app_type_sql, providers_join,
    push_provider_model_filters, push_rollup_date_filters,
};
use crate::error::AppError;
use serde::Deserialize;

pub mod data_quality;
pub mod export;
pub mod forecast;
pub mod fx;
pub mod projects;
pub mod quota_windows;
pub mod sync_status;
pub mod whatif;

/// Dashboard scope shared by the insight queries: the same filters as the
/// usage dashboard's top bar.
#[derive(Debug, Clone, Default, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UsageScope {
    pub start_date: Option<i64>,
    pub end_date: Option<i64>,
    pub app_type: Option<String>,
    pub provider_name: Option<String>,
    pub model: Option<String>,
}

pub(crate) type SqlParams = Vec<Box<dyn rusqlite::ToSql>>;

/// FROM-join and WHERE clause (with params) for `proxy_request_logs l`.
///
/// `include_superseded` keeps session rows that a proxy row already covers
/// (USE-07); every aggregate leaves it `false` so totals match the dashboard.
pub(crate) struct ClauseParts {
    pub join: String,
    pub where_clause: String,
    pub params: SqlParams,
}

pub(crate) fn detail_clause(scope: &UsageScope, include_superseded: bool) -> ClauseParts {
    let mut conditions: Vec<String> = Vec::new();
    let mut params: SqlParams = Vec::new();
    if !include_superseded {
        conditions.push(effective_usage_log_filter("l"));
    }
    if let Some(start) = scope.start_date {
        conditions.push("l.created_at >= ?".to_string());
        params.push(Box::new(start));
    }
    if let Some(end) = scope.end_date {
        conditions.push("l.created_at <= ?".to_string());
        params.push(Box::new(end));
    }
    if let Some(app) = scope.app_type.as_deref() {
        conditions.push(format!("{} = ?", folded_app_type_sql("l.app_type")));
        params.push(Box::new(app.to_string()));
    }
    push_provider_model_filters(
        &mut conditions,
        &mut params,
        "l",
        "p",
        scope.provider_name.as_deref(),
        scope.model.as_deref(),
    );
    ClauseParts {
        join: providers_join("l", "p"),
        where_clause: where_of(&conditions),
        params,
    }
}

/// Same as [`detail_clause`] for `usage_daily_rollups r`; only whole local
/// days fully inside the range are included, as in `get_usage_summary`.
pub(crate) fn rollup_clause(scope: &UsageScope) -> Result<ClauseParts, AppError> {
    let mut conditions: Vec<String> = Vec::new();
    let mut params: SqlParams = Vec::new();
    let bounds = compute_rollup_date_bounds(scope.start_date, scope.end_date)?;
    push_rollup_date_filters(&mut conditions, &mut params, "r.date", &bounds);
    if let Some(app) = scope.app_type.as_deref() {
        conditions.push(format!("{} = ?", folded_app_type_sql("r.app_type")));
        params.push(Box::new(app.to_string()));
    }
    push_provider_model_filters(
        &mut conditions,
        &mut params,
        "r",
        "p",
        scope.provider_name.as_deref(),
        scope.model.as_deref(),
    );
    Ok(ClauseParts {
        join: providers_join("r", "p"),
        where_clause: where_of(&conditions),
        params,
    })
}

fn where_of(conditions: &[String]) -> String {
    if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    }
}

pub(crate) fn param_refs(params: &SqlParams) -> Vec<&dyn rusqlite::ToSql> {
    params.iter().map(|p| p.as_ref()).collect()
}

/// Nano-dollars → USD string with 6 decimals (dashboard format).
pub(crate) fn nanos_to_usd_string(nanos: i64) -> String {
    format!("{:.6}", nanos as f64 / 1e9)
}

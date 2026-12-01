//! AX-05: everything the home overview shows, in one command.
//!
//! The overview card per app (current provider), the proxy and the
//! providers whose breaker is not closed, today's spend against the budgets
//! and pending live-config drifts. The UI loads it with one query
//! (`get_home_overview`) and refreshes it on the events the individual
//! screens already listen to.

use serde::Serialize;

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::services::live_watch::{self, LiveDrift};
use crate::services::provider_status::{self, ProviderRuntimeState};
use crate::services::usage_controls::budget::{self, BudgetPeriod, BudgetStatus, SpendScope};
use crate::services::ProxyService;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct HomeAppSummary {
    pub app: String,
    /// `None` for additive apps (no single current provider) and when
    /// nothing is selected yet.
    pub current_provider_id: Option<String>,
    pub current_provider_name: Option<String>,
    pub provider_count: u32,
    /// Providers live side by side (OpenCode, OpenClaw, Hermes).
    pub additive: bool,
    /// The proxy has taken over this app's live config.
    pub takeover: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct HomeProviderAlert {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    pub state: ProviderRuntimeState,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct HomeProxySummary {
    pub running: bool,
    pub address: String,
    pub port: u16,
    #[cfg_attr(test, ts(type = "number"))]
    pub uptime_seconds: u64,
    #[cfg_attr(test, ts(type = "number"))]
    pub total_requests: u64,
    pub success_rate: f32,
    /// Providers whose breaker is open / half-open, or that are degraded or
    /// rate limited (healthy and unknown ones are left out).
    pub alerts: Vec<HomeProviderAlert>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct HomeOverview {
    pub apps: Vec<HomeAppSummary>,
    pub proxy: HomeProxySummary,
    /// Spend since local midnight (all apps), USD.
    pub today_spend_usd: f64,
    pub budgets: Vec<BudgetStatus>,
    pub drifts: Vec<LiveDrift>,
}

/// The database part: apps (without takeover), today's spend and budgets.
/// `current_of` resolves an app's current provider (the device setting
/// first, see `settings::get_effective_current_provider`).
pub fn database_part<Tz: chrono::TimeZone>(
    db: &Database,
    now: &chrono::DateTime<Tz>,
    current_of: impl Fn(&AppType) -> Result<Option<String>, AppError>,
) -> Result<(Vec<HomeAppSummary>, f64, Vec<BudgetStatus>), AppError> {
    let mut apps = Vec::new();
    for app in AppType::all() {
        let providers = db.get_all_providers(app.as_str())?;
        let additive = app.is_additive_mode();
        let current = if additive {
            None
        } else {
            current_of(&app)?.filter(|id| !id.is_empty())
        };
        let current_name = current
            .as_ref()
            .and_then(|id| providers.get(id))
            .map(|p| p.name.clone());
        apps.push(HomeAppSummary {
            app: app.as_str().to_string(),
            current_provider_id: current,
            current_provider_name: current_name,
            provider_count: providers.len() as u32,
            additive,
            takeover: false,
        });
    }

    let day = budget::window(BudgetPeriod::Daily, None, None, now);
    let today_spend_usd = budget::spend_between(
        db,
        SpendScope::default(),
        day.start_ts,
        day.end_ts,
        day.first_day,
        day.day_after_last,
    )?;
    let budgets = budget::list_budgets(db)
        .iter()
        .map(|b| budget::status_of(db, b, now))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((apps, today_spend_usd, budgets))
}

fn is_alert(state: ProviderRuntimeState) -> bool {
    !matches!(
        state,
        ProviderRuntimeState::Healthy | ProviderRuntimeState::Unknown
    )
}

/// The whole overview (database part on a blocking thread, then the proxy).
pub async fn collect(
    db: std::sync::Arc<Database>,
    proxy: &ProxyService,
) -> Result<HomeOverview, AppError> {
    let db_for_part = db.clone();
    let (mut apps, today_spend_usd, budgets) = tauri::async_runtime::spawn_blocking(move || {
        database_part(&db_for_part, &chrono::Local::now(), |app| {
            crate::settings::get_effective_current_provider(&db_for_part, app)
        })
    })
    .await
    .map_err(|e| AppError::Message(format!("background task failed: {e}")))??;

    let mut summary = HomeProxySummary::default();
    if let Ok(status) = proxy.get_status().await {
        summary.running = status.running;
        summary.address = status.address;
        summary.port = status.port;
        summary.uptime_seconds = status.uptime_seconds;
        summary.total_requests = status.total_requests;
        summary.success_rate = status.success_rate;
    }
    if let Ok(takeover) = proxy.get_takeover_status().await {
        let value = serde_json::to_value(&takeover).unwrap_or_default();
        for app in &mut apps {
            app.takeover = value.get(&app.app).and_then(|v| v.as_bool()) == Some(true);
        }
    }
    if summary.running {
        for app in &apps {
            let names = db.get_all_providers(&app.app)?;
            for status in provider_status::statuses_for_app(&db, proxy, &app.app).await? {
                if !is_alert(status.state) {
                    continue;
                }
                summary.alerts.push(HomeProviderAlert {
                    app: app.app.clone(),
                    provider_name: names
                        .get(&status.provider_id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| status.provider_id.clone()),
                    provider_id: status.provider_id,
                    state: status.state,
                });
            }
        }
    }

    Ok(HomeOverview {
        apps,
        proxy: summary,
        today_spend_usd,
        budgets,
        drifts: live_watch::pending(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;

    #[test]
    fn database_part_lists_every_app_with_its_current_provider() {
        let db = Database::memory().expect("db");
        let provider = Provider::with_id(
            "p1".into(),
            "Relay".into(),
            serde_json::json!({ "env": {} }),
            None,
        );
        db.save_provider("claude", &provider).expect("save");
        db.set_current_provider("claude", "p1").expect("current");

        let (apps, spend, budgets) = database_part(&db, &chrono::Local::now(), |app| {
            db.get_current_provider(app.as_str())
        })
        .expect("overview");
        assert_eq!(apps.len(), AppType::all().count());
        let claude = apps.iter().find(|a| a.app == "claude").expect("claude");
        assert_eq!(claude.current_provider_id.as_deref(), Some("p1"));
        assert_eq!(claude.current_provider_name.as_deref(), Some("Relay"));
        assert_eq!(claude.provider_count, 1);
        assert!(!claude.additive);
        let codex = apps.iter().find(|a| a.app == "codex").expect("codex");
        assert_eq!(codex.current_provider_id, None);
        assert!(apps.iter().any(|a| a.additive));
        assert_eq!(spend, 0.0);
        assert!(budgets.is_empty());
    }

    #[test]
    fn todays_spend_counts_only_today() {
        let db = Database::memory().expect("db");
        let now = chrono::Local::now();
        {
            let conn = db.conn.lock().expect("conn");
            for (id, ts, cost) in [
                ("a", now.timestamp(), "1.25"),
                ("b", now.timestamp() - 3 * 86400, "9.00"),
            ] {
                conn.execute(
                    "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd, latency_ms, status_code,
                        created_at)
                     VALUES (?1, 'p1', 'claude', 'm', 10, 10, ?2, 100, 200, ?3)",
                    rusqlite::params![id, cost, ts],
                )
                .expect("insert");
            }
        }
        let (_, spend, _) = database_part(&db, &now, |_| Ok(None)).expect("overview");
        assert!((spend - 1.25).abs() < 1e-9, "spend {spend}");
    }

    #[test]
    fn only_unhealthy_states_are_alerts() {
        assert!(!is_alert(ProviderRuntimeState::Healthy));
        assert!(!is_alert(ProviderRuntimeState::Unknown));
        assert!(is_alert(ProviderRuntimeState::Open));
        assert!(is_alert(ProviderRuntimeState::HalfOpen));
        assert!(is_alert(ProviderRuntimeState::Degraded));
        assert!(is_alert(ProviderRuntimeState::RateLimited));
    }
}

//! Quick switching from the tray and the mini switcher window (CCS-729).
//!
//! Pinned providers (chosen by the user) and recently used providers (kept
//! by the switch paths) are listed first; each entry carries a health dot
//! from the live breaker / persisted health record. The tray menu and the
//! mini switcher window build their lists from `entries_for_app`, so both
//! show the same order.
//!
//! Pins and recents are stored per app in the database `settings` table
//! (`quick_switch_pinned`, `quick_switch_recent`: JSON `{app: [ids]}`).

use std::collections::HashMap;

use serde::Serialize;

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{CircuitBreakerStats, CircuitState};
use crate::proxy::types::ProviderHealth;

const PINNED_KEY: &str = "quick_switch_pinned";
const RECENT_KEY: &str = "quick_switch_recent";
/// Recently used providers kept per app (the current one included).
pub const MAX_RECENT: usize = 3;

/// Where an entry is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum QuickSection {
    Pinned,
    Recent,
    Other,
}

/// Health dot next to a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HealthDot {
    Healthy,
    Degraded,
    Down,
}

impl HealthDot {
    /// Glyph for the tray menu label.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Healthy => "\u{1F7E2}",  // 🟢
            Self::Degraded => "\u{1F7E1}", // 🟡
            Self::Down => "\u{1F534}",     // 🔴
        }
    }
}

/// One provider in the quick-switch list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct QuickSwitchEntry {
    pub app_type: String,
    pub provider_id: String,
    pub name: String,
    pub is_current: bool,
    pub section: QuickSection,
    pub pinned: bool,
    /// `None` while the proxy is off (no live health to show).
    pub health: Option<HealthDot>,
}

type PerAppIds = HashMap<String, Vec<String>>;

fn read_map(db: &Database, key: &str) -> Result<PerAppIds, AppError> {
    Ok(db
        .get_setting(key)?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

fn write_map(db: &Database, key: &str, map: &PerAppIds) -> Result<(), AppError> {
    let raw = serde_json::to_string(map).map_err(|e| AppError::JsonSerialize { source: e })?;
    db.set_setting(key, &raw)
}

/// Pinned provider ids of an app, in pin order.
pub fn pinned(db: &Database, app: &AppType) -> Result<Vec<String>, AppError> {
    Ok(read_map(db, PINNED_KEY)?
        .remove(app.as_str())
        .unwrap_or_default())
}

/// Pins or unpins a provider. Returns the new pin list.
pub fn set_pinned(
    db: &Database,
    app: &AppType,
    provider_id: &str,
    pin: bool,
) -> Result<Vec<String>, AppError> {
    let mut map = read_map(db, PINNED_KEY)?;
    let list = map.entry(app.as_str().to_string()).or_default();
    list.retain(|id| id != provider_id);
    if pin {
        list.push(provider_id.to_string());
    }
    let result = list.clone();
    write_map(db, PINNED_KEY, &map)?;
    Ok(result)
}

/// Recently used provider ids of an app, most recent first.
pub fn recent(db: &Database, app: &AppType) -> Result<Vec<String>, AppError> {
    Ok(read_map(db, RECENT_KEY)?
        .remove(app.as_str())
        .unwrap_or_default())
}

/// Records a successful switch. Failures are logged, never returned: the
/// switch itself already succeeded.
pub fn record_switch(db: &Database, app: &AppType, provider_id: &str) {
    let result = (|| {
        let mut map = read_map(db, RECENT_KEY)?;
        let list = map.entry(app.as_str().to_string()).or_default();
        push_recent(list, provider_id);
        write_map(db, RECENT_KEY, &map)
    })();
    if let Err(e) = result {
        log::warn!("[QuickSwitch] recording recent provider failed: {e}");
    }
}

/// Moves `provider_id` to the front, keeping at most `MAX_RECENT` ids.
pub fn push_recent(list: &mut Vec<String>, provider_id: &str) {
    list.retain(|id| id != provider_id);
    list.insert(0, provider_id.to_string());
    list.truncate(MAX_RECENT);
}

/// Health dot from the live breaker (preferred) or the persisted record.
pub fn health_dot(
    breaker: Option<&CircuitBreakerStats>,
    record: Option<&ProviderHealth>,
) -> HealthDot {
    match breaker.map(|b| b.state) {
        Some(CircuitState::Open) => HealthDot::Down,
        Some(CircuitState::HalfOpen) => HealthDot::Degraded,
        _ => match record {
            Some(r) if !r.is_healthy => HealthDot::Down,
            Some(r) if r.consecutive_failures > 0 => HealthDot::Degraded,
            _ => HealthDot::Healthy,
        },
    }
}

/// Orders an app's providers: pinned (pin order), then recent (most recent
/// first), then the rest in `sorted` order. Ids that no longer exist are
/// skipped.
#[allow(clippy::too_many_arguments)]
pub fn entries_for_app(
    app: &AppType,
    sorted: &[(&String, &Provider)],
    current_id: &str,
    pinned: &[String],
    recent: &[String],
    breakers: Option<&HashMap<String, CircuitBreakerStats>>,
    health: &HashMap<String, ProviderHealth>,
) -> Vec<QuickSwitchEntry> {
    let by_id: HashMap<&str, &Provider> = sorted.iter().map(|(id, p)| (id.as_str(), *p)).collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(sorted.len());
    let mut push = |id: &str, section: QuickSection, out: &mut Vec<QuickSwitchEntry>| {
        let Some(provider) = by_id.get(id) else {
            return;
        };
        if !seen.insert(id.to_string()) {
            return;
        }
        out.push(QuickSwitchEntry {
            app_type: app.as_str().to_string(),
            provider_id: id.to_string(),
            name: provider.name.clone(),
            is_current: id == current_id,
            section,
            pinned: pinned.iter().any(|p| p == id),
            health: breakers.map(|b| health_dot(b.get(id), health.get(id))),
        });
    };
    for id in pinned {
        push(id, QuickSection::Pinned, &mut out);
    }
    for id in recent {
        push(id, QuickSection::Recent, &mut out);
    }
    for (id, _) in sorted {
        push(id, QuickSection::Other, &mut out);
    }
    out
}

#[cfg(test)]
mod tests;

//! Team policies (CL-02): an optional `policy` section of a signed bundle.
//!
//! * `allowedBaseUrls` — glob patterns for provider base URLs. Providers
//!   outside them are listed as violations; nothing is changed.
//! * `budgets` and `routingRules` — installed when the bundle is applied and
//!   **locked** while the member is subscribed: the UI and the local API
//!   cannot edit or delete them (`team.policy_locked`). A policy budget that
//!   was changed some other way (an old backup, another device) is shown as
//!   a violation, not silently reset.
//! * `proxy` — required proxy settings. Saving other values is refused;
//!   a current value that differs is shown as a violation.
//!
//! Unsubscribing (or a bundle version without the item) unlocks it; the
//! budgets and rules stay as ordinary local items.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::database::Database;
use crate::error::AppError;
use crate::proxy::routing::RoutingRule;
use crate::proxy::types::{AppProxyConfig, GlobalProxyConfig};
use crate::services::usage_controls::budget::Budget;

use super::TeamSubscription;

/// Proxy settings a team requires (`None` = not enforced).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct PolicyProxy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub listen_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub listen_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub enable_logging: Option<bool>,
    /// App → required automatic failover switch.
    #[serde(default)]
    pub auto_failover: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct TeamPolicy {
    /// Glob patterns (`*`, `?`) a provider base URL must match.
    #[serde(default)]
    pub allowed_base_urls: Vec<String>,
    #[serde(default)]
    pub budgets: Vec<Budget>,
    /// App → rules (evaluated before the member's own rules).
    #[serde(default)]
    pub routing_rules: BTreeMap<String, Vec<RoutingRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub proxy: Option<PolicyProxy>,
}

impl TeamPolicy {
    pub fn is_empty(&self) -> bool {
        self.allowed_base_urls.is_empty()
            && self.budgets.is_empty()
            && self.routing_rules.is_empty()
            && self.proxy.is_none()
    }

    /// Reject a policy that could never be satisfied or installed.
    pub fn validate(&self) -> Result<(), AppError> {
        for b in &self.budgets {
            b.validate()?;
        }
        for app in self.routing_rules.keys() {
            app.parse::<crate::app_config::AppType>()?;
        }
        if let Some(p) = &self.proxy {
            for app in p.auto_failover.keys() {
                app.parse::<crate::app_config::AppType>()?;
            }
        }
        Ok(())
    }
}

/// One way the local configuration does not follow a team policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct PolicyViolation {
    pub subscription_id: String,
    pub team: String,
    /// `base_url`, `budget`, `routing_rule` or `proxy`.
    pub kind: String,
    /// Provider key, budget id, rule id or proxy field.
    pub item: String,
    pub detail: String,
}

/// What is locked by the policies of all subscriptions.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct PolicyLocks {
    pub budget_ids: Vec<String>,
    /// Budget id → team that locks it.
    pub budget_teams: BTreeMap<String, String>,
    /// App → rule ids.
    pub routing_rule_ids: BTreeMap<String, Vec<String>>,
    /// Proxy fields (`listenAddress`, `autoFailover.claude`, …).
    pub proxy_fields: Vec<String>,
}

fn locked_error(what: &str, team: &str) -> AppError {
    AppError::localized(
        "team.policy_locked",
        format!("「{what}」由团队「{team}」的策略锁定，退订后才能修改"),
        format!("\"{what}\" is locked by the policy of team \"{team}\"; unsubscribe to change it."),
    )
}

fn subscriptions(db: &Database) -> Vec<TeamSubscription> {
    db.get_setting(super::SUBSCRIPTIONS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// `(team name, policy)` of every subscription that installed one.
fn policies(db: &Database) -> Vec<(TeamSubscription, TeamPolicy)> {
    subscriptions(db)
        .into_iter()
        .filter_map(|s| s.policy.clone().map(|p| (s, p)))
        .collect()
}

fn team_of(s: &TeamSubscription) -> String {
    s.team.clone().unwrap_or_else(|| s.name.clone())
}

pub fn locks(db: &Database) -> PolicyLocks {
    let mut out = PolicyLocks::default();
    for (sub, p) in policies(db) {
        for b in &p.budgets {
            out.budget_ids.push(b.id.clone());
            out.budget_teams.insert(b.id.clone(), team_of(&sub));
        }
        for (app, rules) in &p.routing_rules {
            out.routing_rule_ids
                .entry(app.clone())
                .or_default()
                .extend(rules.iter().map(|r| r.id.clone()));
        }
        if let Some(proxy) = &p.proxy {
            out.proxy_fields.extend(proxy_field_names(proxy));
        }
    }
    out.budget_ids.sort();
    out.budget_ids.dedup();
    out
}

fn proxy_field_names(p: &PolicyProxy) -> Vec<String> {
    let mut out = Vec::new();
    if p.listen_address.is_some() {
        out.push("listenAddress".into());
    }
    if p.listen_port.is_some() {
        out.push("listenPort".into());
    }
    if p.enable_logging.is_some() {
        out.push("enableLogging".into());
    }
    out.extend(p.auto_failover.keys().map(|a| format!("autoFailover.{a}")));
    out
}

/// Refuse a budget list that edits or drops a policy budget (CL-02).
pub fn check_budgets(db: &Database, next: &[Budget]) -> Result<(), AppError> {
    for (sub, p) in policies(db) {
        for locked in &p.budgets {
            match next.iter().find(|b| b.id == locked.id) {
                Some(b) if b == locked => {}
                _ => return Err(locked_error(&locked.name, &team_of(&sub))),
            }
        }
    }
    Ok(())
}

/// Refuse a rule list for `app` that edits or drops a policy rule.
pub fn check_routing_rules(db: &Database, app: &str, next: &[RoutingRule]) -> Result<(), AppError> {
    for (sub, p) in policies(db) {
        for locked in p.routing_rules.get(app).into_iter().flatten() {
            let same = next.iter().any(|r| same_rule(r, locked));
            if !same {
                return Err(locked_error(&locked.name, &team_of(&sub)));
            }
        }
    }
    Ok(())
}

fn same_rule(a: &RoutingRule, b: &RoutingRule) -> bool {
    a.id == b.id
        && a.name.trim() == b.name.trim()
        && a.enabled == b.enabled
        && a.conditions == b.conditions
        && a.target_provider_id == b.target_provider_id
        && a.model_rewrite
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            == b.model_rewrite
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
}

/// Refuse global proxy settings that differ from a policy.
pub fn check_global_proxy(db: &Database, next: &GlobalProxyConfig) -> Result<(), AppError> {
    for (sub, p) in policies(db) {
        let Some(proxy) = &p.proxy else { continue };
        let bad = proxy
            .listen_address
            .as_ref()
            .is_some_and(|a| *a != next.listen_address)
            || proxy.listen_port.is_some_and(|v| v != next.listen_port)
            || proxy
                .enable_logging
                .is_some_and(|v| v != next.enable_logging);
        if bad {
            return Err(locked_error("proxy", &team_of(&sub)));
        }
    }
    Ok(())
}

/// Refuse per-app proxy settings that differ from a policy.
pub fn check_app_proxy(db: &Database, next: &AppProxyConfig) -> Result<(), AppError> {
    for (sub, p) in policies(db) {
        let required = p
            .proxy
            .as_ref()
            .and_then(|x| x.auto_failover.get(&next.app_type));
        if required.is_some_and(|v| *v != next.auto_failover_enabled) {
            return Err(locked_error("auto failover", &team_of(&sub)));
        }
    }
    Ok(())
}

// ─── Install ─────────────────────────────────────────────────

/// Install `policy`'s budgets and routing rules (replacing items with the
/// same id), after the bundle was applied.
pub(crate) fn install(db: &Database, policy: &TeamPolicy) -> Result<(), AppError> {
    use crate::services::usage_controls::budget;
    if !policy.budgets.is_empty() {
        let mut list = budget::list_budgets(db);
        for b in &policy.budgets {
            match list.iter_mut().find(|x| x.id == b.id) {
                Some(x) => *x = b.clone(),
                None => list.push(b.clone()),
            }
        }
        budget::store_budgets(db, &list)?;
    }
    for (app, rules) in &policy.routing_rules {
        let current = crate::proxy::routing::list_rules(db, app)?;
        let mut next: Vec<RoutingRule> = rules.clone();
        next.extend(
            current
                .into_iter()
                .filter(|r| !rules.iter().any(|p| p.id == r.id)),
        );
        crate::proxy::routing::store_rules(db, app, &next)?;
    }
    Ok(())
}

// ─── Violations ──────────────────────────────────────────────

/// Base URLs in a provider's settings (any `*base_url*` / `baseURL` string,
/// and `base_url` in a Codex `config` TOML).
pub(crate) fn provider_base_urls(settings: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, val) in m {
                    let key = k.to_ascii_lowercase().replace(['_', '-'], "");
                    match val {
                        Value::String(s) if key.ends_with("baseurl") && !s.trim().is_empty() => {
                            out.push(s.trim().to_string())
                        }
                        Value::String(s) if k == "config" => {
                            if let Some(u) = crate::codex_config::extract_codex_base_url(s) {
                                out.push(u);
                            }
                        }
                        _ => walk(val, out),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(settings, &mut out);
    out.sort();
    out.dedup();
    out
}

pub(crate) fn url_allowed(patterns: &[String], url: &str) -> bool {
    patterns.is_empty()
        || patterns
            .iter()
            .any(|p| crate::proxy::routing::glob_match(p.trim(), url))
}

/// Everything that does not follow the policies right now.
pub async fn violations(db: &Database) -> Result<Vec<PolicyViolation>, AppError> {
    let mut out = Vec::new();
    let all = policies(db);
    if all.is_empty() {
        return Ok(out);
    }
    let budgets = crate::services::usage_controls::budget::list_budgets(db);
    let global = db.get_global_proxy_config().await.ok();
    for (sub, p) in &all {
        let v = |kind: &str, item: String, detail: String| PolicyViolation {
            subscription_id: sub.id.clone(),
            team: team_of(sub),
            kind: kind.into(),
            item,
            detail,
        };
        if !p.allowed_base_urls.is_empty() {
            for app in crate::app_config::AppType::all() {
                for (id, provider) in db.get_all_providers(app.as_str())? {
                    for url in provider_base_urls(&provider.settings_config) {
                        if !url_allowed(&p.allowed_base_urls, &url) {
                            out.push(v(
                                "base_url",
                                format!("{}/{id}", app.as_str()),
                                format!("{}: {url}", provider.name),
                            ));
                        }
                    }
                }
            }
        }
        for locked in &p.budgets {
            if budgets.iter().find(|b| b.id == locked.id) != Some(locked) {
                out.push(v("budget", locked.id.clone(), locked.name.clone()));
            }
        }
        for (app, rules) in &p.routing_rules {
            let current = crate::proxy::routing::list_rules(db, app)?;
            for locked in rules {
                if !current.iter().any(|r| same_rule(r, locked)) {
                    out.push(v(
                        "routing_rule",
                        format!("{app}/{}", locked.id),
                        locked.name.clone(),
                    ));
                }
            }
        }
        if let (Some(proxy), Some(g)) = (&p.proxy, &global) {
            if proxy
                .listen_address
                .as_ref()
                .is_some_and(|a| *a != g.listen_address)
            {
                out.push(v("proxy", "listenAddress".into(), g.listen_address.clone()));
            }
            if proxy.listen_port.is_some_and(|x| x != g.listen_port) {
                out.push(v("proxy", "listenPort".into(), g.listen_port.to_string()));
            }
            if proxy.enable_logging.is_some_and(|x| x != g.enable_logging) {
                out.push(v(
                    "proxy",
                    "enableLogging".into(),
                    g.enable_logging.to_string(),
                ));
            }
            for (app, want) in &proxy.auto_failover {
                if let Ok(c) = db.get_proxy_config_for_app(app).await {
                    if c.auto_failover_enabled != *want {
                        out.push(v(
                            "proxy",
                            format!("autoFailover.{app}"),
                            c.auto_failover_enabled.to_string(),
                        ));
                    }
                }
            }
        }
    }
    Ok(out)
}

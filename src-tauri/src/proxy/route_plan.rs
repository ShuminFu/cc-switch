//! The ordered provider list for one request (PX-02, RT-04, RT-05, RT-06).
//!
//! [`plan`] is what `RequestContext::new` runs: the healthy candidates from
//! the `ProviderRouter` (failover queue, balancing, sticky sessions,
//! emergency provider), then the first matching routing rule moves its
//! target to the front, then providers whose context window cannot hold the
//! estimated prompt are skipped. The routing simulator ([`simulate`]) runs
//! the very same function without side effects, so its order is the order
//! a real request would get.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::provider_router::ProviderRouter;
use crate::proxy::routing::{self, RequestFacts, RoutingRule};
use crate::proxy::types::FailoverPolicy;

/// Context window of `provider` for `model` (RT-04): the provider's own
/// `contextWindow`, else the built-in table for the model it is sent.
pub fn provider_context_window(provider: &Provider, model: &str) -> Option<u64> {
    if let Some(window) = provider
        .meta
        .as_ref()
        .and_then(|m| m.context_window)
        .filter(|w| *w > 0)
    {
        return Some(window);
    }
    let mapped = crate::proxy::model_mapper::ModelMapping::from_provider(provider).map_model(model);
    crate::model_capabilities::context_window(&mapped)
}

/// One routing decision, for the inspector (RT-04) and the simulator (RT-06).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteDecision {
    pub provider_id: String,
    pub provider_name: String,
    /// `rule_target`, `context_window`, `context_overflow`, `spend_limit`,
    /// `budget`, `circuit_open`, `unavailable`, `rule_target_unavailable`.
    pub reason: String,
    /// Extra facts, e.g. `"estimated 210000 > window 200000"`.
    #[serde(default)]
    pub detail: String,
}

impl RouteDecision {
    pub fn new(provider: &Provider, reason: &str, detail: impl Into<String>) -> Self {
        Self {
            provider_id: provider.id.clone(),
            provider_name: provider.name.clone(),
            reason: reason.to_string(),
            detail: detail.into(),
        }
    }

    /// One line for logs and the inspector.
    pub fn summary(&self) -> String {
        if self.detail.is_empty() {
            format!("{}: {}", self.provider_name, self.reason)
        } else {
            format!("{}: {} ({})", self.provider_name, self.reason, self.detail)
        }
    }
}

/// Inputs of [`plan`].
pub struct PlanInput<'a> {
    pub app_type: &'a str,
    pub facts: RequestFacts<'a>,
    pub policy: &'a FailoverPolicy,
    pub sticky_key: Option<&'a str>,
    /// Prompt size for the context-window check.
    pub prompt: PromptSize<'a>,
}

/// How big the prompt is (RT-04).
#[derive(Clone, Copy)]
pub enum PromptSize<'a> {
    /// Not checked.
    Unknown,
    Tokens(u64),
    /// Estimated from the body, and only when some candidate's window could
    /// be too small for it.
    Body(&'a Value),
}

/// The ordered candidates for one request.
pub struct RoutePlan {
    pub providers: Vec<Provider>,
    /// The matched rule, when its target could be used.
    pub rule: Option<RoutingRule>,
    /// Matched rule whose target was unavailable.
    pub unavailable_rule: Option<RoutingRule>,
    /// Why providers moved or were skipped.
    pub decisions: Vec<RouteDecision>,
}

/// Move (or insert) the routing target to the front of `providers`
/// (PX-02). Returns false when the target is unknown or unavailable.
async fn apply_routing_target(
    router: &ProviderRouter,
    db: &Database,
    app_type: &str,
    target_id: &str,
    providers: &mut Vec<Provider>,
) -> bool {
    if let Some(pos) = providers.iter().position(|p| p.id == target_id) {
        let p = providers.remove(pos);
        providers.insert(0, p);
        return true;
    }
    let Ok(Some(target)) = db.get_provider_by_id(target_id, app_type) else {
        return false;
    };
    if !router.is_routable(&target, app_type).await {
        return false;
    }
    providers.insert(0, target);
    true
}

/// Build the ordered candidate list. `dry_run` skips the budget throttle
/// delay (simulator); everything else is identical.
pub async fn plan(
    router: &ProviderRouter,
    db: &Database,
    input: PlanInput<'_>,
    dry_run: bool,
) -> Result<RoutePlan, AppError> {
    let app_type = input.app_type;
    let mut providers = if dry_run {
        router
            .select_providers_dry_run(app_type, input.policy, input.sticky_key)
            .await?
    } else {
        router
            .select_providers_with(app_type, input.policy, input.sticky_key)
            .await?
    };
    let mut decisions = Vec::new();
    let mut rule = None;
    let mut unavailable_rule = None;

    // PX-02: routing rules run before failover; the target provider goes
    // first and the normal chain stays behind it as fallback.
    if let Some(matched) = routing::match_request(db, app_type, &input.facts) {
        if apply_routing_target(
            router,
            db,
            app_type,
            &matched.target_provider_id,
            &mut providers,
        )
        .await
        {
            decisions.push(RouteDecision::new(
                &providers[0],
                "rule_target",
                matched.name.clone(),
            ));
            rule = Some(matched);
        } else {
            unavailable_rule = Some(matched);
        }
    }

    // RT-04: skip providers whose context window cannot hold the prompt;
    // if none can, keep the list (the upstream decides).
    let model_for = |p: &Provider| -> String {
        match &rule {
            Some(r) if r.target_provider_id == p.id => r
                .model_rewrite
                .clone()
                .unwrap_or_else(|| input.facts.model.to_string()),
            _ => input.facts.model.to_string(),
        }
    };
    let estimate = match input.prompt {
        PromptSize::Unknown => None,
        PromptSize::Tokens(tokens) => Some(tokens),
        PromptSize::Body(body) => {
            let smallest = providers
                .iter()
                .filter_map(|p| provider_context_window(p, &model_for(p)))
                .min();
            needs_estimate(body, smallest)
                .then(|| crate::proxy::token_estimate::estimate_input_tokens(body))
        }
    };
    if let Some(estimate) = estimate {
        let too_small: HashSet<String> = providers
            .iter()
            .filter(|p| {
                provider_context_window(p, &model_for(p)).is_some_and(|window| estimate > window)
            })
            .map(|p| p.id.clone())
            .collect();
        if !too_small.is_empty() && too_small.len() < providers.len() {
            for p in providers.iter().filter(|p| too_small.contains(&p.id)) {
                let window = provider_context_window(p, &model_for(p)).unwrap_or_default();
                decisions.push(RouteDecision::new(
                    p,
                    "context_window",
                    format!("estimated {estimate} > window {window}"),
                ));
            }
            providers.retain(|p| !too_small.contains(&p.id));
        }
    }

    Ok(RoutePlan {
        providers,
        rule,
        unavailable_rule,
        decisions,
    })
}

/// Whether the plan needs a token estimate at all: only when some candidate
/// has a known window that the cheap upper bound could exceed (RT-04).
pub fn needs_estimate(body: &Value, smallest_window: Option<u64>) -> bool {
    smallest_window
        .is_some_and(|window| crate::proxy::token_estimate::upper_bound_tokens(body) > window)
}

// ---------------------------------------------------------------------------
// RT-06: routing simulator
// ---------------------------------------------------------------------------

/// "Which provider would serve this?" inputs. Either the form fields or a
/// request body (e.g. a captured request) describe the request.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutingSimulationInput {
    pub model: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub body_bytes: u64,
    pub stream: bool,
    pub has_tools: bool,
    /// Active project id (defaults to the app's current project).
    pub project_id: Option<String>,
    /// Client working directory.
    pub cwd: Option<String>,
    pub session_id: Option<String>,
    /// Local time `HH:MM` (defaults to now).
    pub time: Option<String>,
    /// Prompt size for the context-window check.
    #[cfg_attr(test, ts(type = "number | null"))]
    pub estimated_tokens: Option<u64>,
    /// A full request body; when set it replaces the shape fields above.
    #[cfg_attr(test, ts(type = "unknown"))]
    pub body: Option<Value>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulatedCandidate {
    pub provider_id: String,
    pub provider_name: String,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingSimulationResult {
    /// Providers in the order they would be tried.
    pub candidates: Vec<SimulatedCandidate>,
    /// Providers that would be skipped or moved, and why.
    pub decisions: Vec<RouteDecision>,
    pub matched_rule_id: Option<String>,
    pub matched_rule_name: Option<String>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub estimated_tokens: Option<u64>,
    /// Set when no provider would serve the request.
    pub error: Option<String>,
}

/// Run [`plan`] for a described request without sending anything.
pub async fn simulate(
    router: &ProviderRouter,
    db: &Database,
    app_type: &str,
    input: &RoutingSimulationInput,
) -> RoutingSimulationResult {
    let policy = FailoverPolicy::load(db, app_type);
    let now = input
        .time
        .as_deref()
        .and_then(|t| chrono::NaiveTime::parse_from_str(t.trim(), "%H:%M").ok())
        .unwrap_or_else(|| chrono::Local::now().time());
    let active_project = input.project_id.clone().or_else(|| {
        let conn = db.conn.lock().unwrap_or_else(|e| e.into_inner());
        crate::services::usage_controls::projects::active_project_on_conn(&conn, app_type)
    });
    let model = input
        .body
        .as_ref()
        .and_then(|b| b.get("model"))
        .and_then(Value::as_str)
        .unwrap_or(&input.model)
        .to_string();
    let cwd = input.cwd.clone().or_else(|| {
        input
            .body
            .as_ref()
            .and_then(crate::proxy::client_cwd::extract_client_cwd)
    });
    let shape = match &input.body {
        Some(body) => routing::RequestShape::Body(body),
        None => routing::RequestShape::Given {
            stream: input.stream,
            has_tools: input.has_tools,
            body_bytes: input.body_bytes as usize,
        },
    };
    let estimated_tokens = input.estimated_tokens.or_else(|| {
        input
            .body
            .as_ref()
            .map(crate::proxy::token_estimate::estimate_input_tokens)
    });
    // Sticky sessions pin by the client session id.
    let sticky_key = if policy.sticky_sessions {
        input.session_id.as_deref()
    } else {
        None
    };
    let facts = RequestFacts {
        model: &model,
        shape,
        now,
        project_id: active_project.as_deref(),
        cwd: cwd.as_deref(),
        session_id: input.session_id.as_deref(),
    };
    let planned = plan(
        router,
        db,
        PlanInput {
            app_type,
            facts,
            policy: &policy,
            sticky_key,
            prompt: estimated_tokens.map_or(PromptSize::Unknown, PromptSize::Tokens),
        },
        true,
    )
    .await;
    let mut result = RoutingSimulationResult {
        candidates: Vec::new(),
        decisions: Vec::new(),
        matched_rule_id: None,
        matched_rule_name: None,
        estimated_tokens,
        error: None,
    };
    let planned = match planned {
        Ok(planned) => planned,
        Err(e) => {
            result.error = Some(e.to_string());
            result.decisions = unavailable_decisions(router, db, app_type, &[]).await;
            return result;
        }
    };
    result.candidates = planned
        .providers
        .iter()
        .map(|p| SimulatedCandidate {
            provider_id: p.id.clone(),
            provider_name: p.name.clone(),
        })
        .collect();
    if let Some(rule) = planned.rule.as_ref().or(planned.unavailable_rule.as_ref()) {
        result.matched_rule_id = Some(rule.id.clone());
        result.matched_rule_name = Some(rule.name.clone());
    }
    result.decisions = planned.decisions;
    if let Some(rule) = &planned.unavailable_rule {
        if let Ok(Some(target)) = db.get_provider_by_id(&rule.target_provider_id, app_type) {
            result.decisions.push(RouteDecision::new(
                &target,
                "rule_target_unavailable",
                rule.name.clone(),
            ));
        }
    }
    let shown: Vec<String> = result
        .candidates
        .iter()
        .map(|c| c.provider_id.clone())
        .chain(result.decisions.iter().map(|d| d.provider_id.clone()))
        .collect();
    result
        .decisions
        .extend(unavailable_decisions(router, db, app_type, &shown).await);
    result
}

/// Why the queued providers that are not candidates were left out.
async fn unavailable_decisions(
    router: &ProviderRouter,
    db: &Database,
    app_type: &str,
    shown: &[String],
) -> Vec<RouteDecision> {
    let mut out = Vec::new();
    let Ok(all) = db.get_all_providers(app_type) else {
        return out;
    };
    let failover = db
        .get_proxy_config_for_app(app_type)
        .await
        .map(|c| c.auto_failover_enabled)
        .unwrap_or(false);
    let queue: Vec<String> = if failover {
        db.get_failover_queue(app_type)
            .map(|q| q.into_iter().map(|i| i.provider_id).collect())
            .unwrap_or_default()
    } else {
        db.get_current_provider(app_type)
            .ok()
            .flatten()
            .into_iter()
            .collect()
    };
    for id in queue {
        if shown.contains(&id) {
            continue;
        }
        let Some(provider) = all.get(&id) else {
            continue;
        };
        let reason = router
            .unavailable_reason(provider, app_type)
            .await
            .unwrap_or("unavailable");
        out.push(RouteDecision::new(provider, reason, ""));
    }
    out
}

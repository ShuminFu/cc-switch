//! Routing gauges of the Prometheus exposition (CCS-1313): budget spend vs
//! limit, provider limit queues, shadow comparison, quota and balance
//! demotions, and inbound-key spend — so users need not poll IPC.
//!
//! Label sets stay bounded: providers come from the routing snapshot or the
//! registries (which forget deleted providers), keys from the key list.

use super::prometheus::{family, sample};
use crate::proxy::provider_router::ProviderRouter;
use crate::proxy::routing::budget::{self, BudgetPeriod, BudgetScope};

/// One scope's spend in one period.
#[derive(Debug, Clone)]
pub struct BudgetSample {
    /// `global`, `app:<app>` or `provider:<app>:<id>`.
    pub scope: String,
    pub period: &'static str,
    pub spent_usd: f64,
    pub limit_usd: Option<f64>,
}

/// Limit-queue state of one provider.
#[derive(Debug, Clone)]
pub struct LimitSample {
    pub app: String,
    pub provider: String,
    pub in_flight: u32,
    pub queued_total: u64,
    pub rejected_total: u64,
}

/// Shadow comparison of one candidate since start.
#[derive(Debug, Clone)]
pub struct ShadowMetric {
    pub app: String,
    pub candidate: String,
    pub samples: u64,
    pub errors: u64,
    pub avg_similarity: Option<f64>,
    pub primary_cost_usd: f64,
    pub shadow_cost_usd: f64,
}

/// A provider tried last or skipped because of its quota or balance.
#[derive(Debug, Clone)]
pub struct DemotionSample {
    pub app: String,
    pub provider: String,
    /// `quota` or `balance`.
    pub source: &'static str,
}

/// A provider's last prepaid balance.
#[derive(Debug, Clone)]
pub struct BalanceSample {
    pub app: String,
    pub provider: String,
    pub remaining: f64,
}

/// An inbound key's spend in one period.
#[derive(Debug, Clone)]
pub struct KeySpendSample {
    pub key: String,
    pub key_id: String,
    pub period: &'static str,
    pub spend_usd: f64,
}

#[derive(Debug, Clone, Default)]
pub struct RoutingSamples {
    pub budgets: Vec<BudgetSample>,
    pub limits: Vec<LimitSample>,
    pub shadow: Vec<ShadowMetric>,
    pub demotions: Vec<DemotionSample>,
    pub balances: Vec<BalanceSample>,
    pub key_spend: Vec<KeySpendSample>,
}

fn period_label(period: BudgetPeriod) -> &'static str {
    match period {
        BudgetPeriod::Daily => "daily",
        BudgetPeriod::Monthly => "monthly",
    }
}

/// Gathers the routing samples of a running proxy (no database call).
pub async fn collect(router: &ProviderRouter) -> RoutingSamples {
    let mut out = RoutingSamples::default();
    let snapshot = router.snapshot().await.ok();
    let spend = router.spend_counters().await;
    let today = budget::today();
    let quotas = router.quota_registry();
    let mut scope = |label: String, scope: BudgetScope, limits: Option<&budget::BudgetLimits>| {
        for period in [BudgetPeriod::Daily, BudgetPeriod::Monthly] {
            let limit = limits.and_then(|l| match period {
                BudgetPeriod::Daily => l.daily_usd,
                BudgetPeriod::Monthly => l.monthly_usd,
            });
            out.budgets.push(BudgetSample {
                scope: label.clone(),
                period: period_label(period),
                spent_usd: spend.spent(&scope, period, today),
                limit_usd: limit,
            });
        }
    };
    scope(
        "global".into(),
        BudgetScope::Global,
        snapshot.as_ref().map(|s| &s.policy.global_budget),
    );
    for app in crate::app_config::AppType::all() {
        let app = app.as_str();
        let policy = snapshot.as_ref().map(|s| s.policy.app(app).into_owned());
        scope(
            format!("app:{app}"),
            BudgetScope::App {
                app: app.to_string(),
            },
            policy.as_ref().map(|p| &p.budget),
        );
        if let Some(snapshot) = &snapshot {
            let mut providers: Vec<_> = snapshot.app(app).providers.values().cloned().collect();
            providers.sort_by(|a, b| a.id.cmp(&b.id));
            for provider in &providers {
                let (limits, _) =
                    crate::proxy::provider_router::provider_budget(snapshot, app, provider);
                if !limits.is_empty() {
                    scope(
                        format!("provider:{app}:{}", provider.id),
                        BudgetScope::Provider {
                            app: app.to_string(),
                            provider_id: provider.id.clone(),
                        },
                        Some(&limits),
                    );
                }
                if let Some(reading) = quotas.balance(app, &provider.id) {
                    out.balances.push(BalanceSample {
                        app: app.to_string(),
                        provider: provider.id.clone(),
                        remaining: reading.remaining,
                    });
                }
                if crate::proxy::provider_router::balance_low(snapshot, app, provider, quotas)
                    .is_some()
                {
                    out.demotions.push(DemotionSample {
                        app: app.to_string(),
                        provider: provider.id.clone(),
                        source: "balance",
                    });
                }
            }
        }
        for exhausted in quotas.list(app) {
            out.demotions.push(DemotionSample {
                app: app.to_string(),
                provider: exhausted.provider_id,
                source: "quota",
            });
        }
        for usage in router.limits().usage(app) {
            out.limits.push(LimitSample {
                app: app.to_string(),
                provider: usage.provider_id,
                in_flight: usage.in_flight,
                queued_total: usage.queued,
                rejected_total: usage.rejected,
            });
        }
        for report in crate::proxy::routing::shadow::store().report(app) {
            out.shadow.push(ShadowMetric {
                app: app.to_string(),
                candidate: report.provider_id,
                samples: report.samples,
                errors: report.errors,
                avg_similarity: report.avg_similarity,
                primary_cost_usd: report.primary_cost_usd,
                shadow_cost_usd: report.shadow_cost_usd,
            });
        }
    }
    out
}

/// Spend of every inbound key today and this month (local days), from the
/// request log and its rollups.
pub fn key_spend(db: &crate::database::Database) -> Vec<KeySpendSample> {
    let (day, month) = budget::period_starts(budget::today());
    let Ok(usage) = db.inbound_key_usage(day, month) else {
        return Vec::new();
    };
    let Ok(keys) = db.list_inbound_keys() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in keys {
        let spent = usage.get(&key.id);
        for (period, usd) in [
            ("daily", spent.map_or(0.0, |u| u.cost_today_usd)),
            ("monthly", spent.map_or(0.0, |u| u.cost_month_usd)),
        ] {
            out.push(KeySpendSample {
                key: key.name.clone(),
                key_id: key.id.clone(),
                period,
                spend_usd: usd,
            });
        }
    }
    out
}

/// Renders the routing families.
pub fn render(samples: &RoutingSamples) -> String {
    let mut out = String::new();
    let w = &mut out;
    family(
        w,
        "ccswitch_budget_spent_usd",
        "gauge",
        "Spend in US dollars counted against routing budgets, by scope (global, app:<app>, provider:<app>:<id>) and period.",
    );
    for b in &samples.budgets {
        sample(
            w,
            "ccswitch_budget_spent_usd",
            &[("scope", &b.scope), ("period", b.period)],
            b.spent_usd,
        );
    }
    family(
        w,
        "ccswitch_budget_limit_usd",
        "gauge",
        "Configured routing budget in US dollars, by scope and period.",
    );
    for b in &samples.budgets {
        if let Some(limit) = b.limit_usd {
            sample(
                w,
                "ccswitch_budget_limit_usd",
                &[("scope", &b.scope), ("period", b.period)],
                limit,
            );
        }
    }
    family(
        w,
        "ccswitch_provider_inflight",
        "gauge",
        "Requests holding a slot of a provider's concurrency limit.",
    );
    for l in &samples.limits {
        sample(
            w,
            "ccswitch_provider_inflight",
            &[("app", &l.app), ("provider", &l.provider)],
            l.in_flight as f64,
        );
    }
    family(
        w,
        "ccswitch_provider_queued_total",
        "counter",
        "Requests that waited in a provider's limit queue.",
    );
    for l in &samples.limits {
        sample(
            w,
            "ccswitch_provider_queued_total",
            &[("app", &l.app), ("provider", &l.provider)],
            l.queued_total as f64,
        );
    }
    family(
        w,
        "ccswitch_provider_queue_rejected_total",
        "counter",
        "Requests that gave up waiting for a provider's limits.",
    );
    for l in &samples.limits {
        sample(
            w,
            "ccswitch_provider_queue_rejected_total",
            &[("app", &l.app), ("provider", &l.provider)],
            l.rejected_total as f64,
        );
    }
    family(
        w,
        "ccswitch_provider_quota_demoted",
        "gauge",
        "1 while a provider is demoted or blocked by an exhausted quota (source quota) or a balance under its threshold (source balance).",
    );
    for d in &samples.demotions {
        sample(
            w,
            "ccswitch_provider_quota_demoted",
            &[
                ("app", &d.app),
                ("provider", &d.provider),
                ("source", d.source),
            ],
            1.0,
        );
    }
    family(
        w,
        "ccswitch_provider_balance",
        "gauge",
        "Last prepaid balance a provider reported, in its own currency.",
    );
    for b in &samples.balances {
        sample(
            w,
            "ccswitch_provider_balance",
            &[("app", &b.app), ("provider", &b.provider)],
            b.remaining,
        );
    }
    family(
        w,
        "ccswitch_shadow_samples_total",
        "counter",
        "Shadow mirrors compared since start, by candidate.",
    );
    for s in &samples.shadow {
        sample(
            w,
            "ccswitch_shadow_samples_total",
            &[("app", &s.app), ("candidate", &s.candidate)],
            s.samples as f64,
        );
    }
    family(
        w,
        "ccswitch_shadow_errors_total",
        "counter",
        "Shadow mirrors that failed since start, by candidate.",
    );
    for s in &samples.shadow {
        sample(
            w,
            "ccswitch_shadow_errors_total",
            &[("app", &s.app), ("candidate", &s.candidate)],
            s.errors as f64,
        );
    }
    family(
        w,
        "ccswitch_shadow_similarity",
        "gauge",
        "Average 0-1 answer similarity of a shadow candidate against the primary since start.",
    );
    for s in &samples.shadow {
        if let Some(sim) = s.avg_similarity {
            sample(
                w,
                "ccswitch_shadow_similarity",
                &[("app", &s.app), ("candidate", &s.candidate)],
                sim,
            );
        }
    }
    family(
        w,
        "ccswitch_shadow_cost_usd_total",
        "counter",
        "Cost in US dollars of compared shadow requests since start: the candidate's (side shadow) and the primary's (side primary).",
    );
    for s in &samples.shadow {
        for (side, usd) in [
            ("primary", s.primary_cost_usd),
            ("shadow", s.shadow_cost_usd),
        ] {
            sample(
                w,
                "ccswitch_shadow_cost_usd_total",
                &[("app", &s.app), ("candidate", &s.candidate), ("side", side)],
                usd,
            );
        }
    }
    family(
        w,
        "ccswitch_inbound_key_spend_usd",
        "gauge",
        "Spend in US dollars of requests made with an inbound API key, today (daily) and this month (monthly).",
    );
    for k in &samples.key_spend {
        sample(
            w,
            "ccswitch_inbound_key_spend_usd",
            &[("key", &k.key), ("key_id", &k.key_id), ("period", k.period)],
            k.spend_usd,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_families_validate() {
        let samples = RoutingSamples {
            budgets: vec![BudgetSample {
                scope: "provider:claude:p\"1".into(),
                period: "daily",
                spent_usd: 0.25,
                limit_usd: Some(1.0),
            }],
            limits: vec![LimitSample {
                app: "claude".into(),
                provider: "p".into(),
                in_flight: 2,
                queued_total: 5,
                rejected_total: 1,
            }],
            shadow: vec![ShadowMetric {
                app: "claude".into(),
                candidate: "b".into(),
                samples: 3,
                errors: 1,
                avg_similarity: Some(0.5),
                primary_cost_usd: 0.1,
                shadow_cost_usd: 0.2,
            }],
            demotions: vec![DemotionSample {
                app: "claude".into(),
                provider: "p".into(),
                source: "balance",
            }],
            balances: vec![BalanceSample {
                app: "claude".into(),
                provider: "p".into(),
                remaining: 3.5,
            }],
            key_spend: vec![KeySpendSample {
                key: "laptop".into(),
                key_id: "k1".into(),
                period: "monthly",
                spend_usd: 1.5,
            }],
        };
        let text = render(&samples);
        super::super::prometheus::tests::validate_exposition(&text)
            .unwrap_or_else(|e| panic!("{e}\n{text}"));
        for line in [
            "ccswitch_budget_spent_usd{scope=\"provider:claude:p\\\"1\",period=\"daily\"} 0.25",
            "ccswitch_budget_limit_usd{scope=\"provider:claude:p\\\"1\",period=\"daily\"} 1",
            "ccswitch_provider_inflight{app=\"claude\",provider=\"p\"} 2",
            "ccswitch_provider_queue_rejected_total{app=\"claude\",provider=\"p\"} 1",
            "ccswitch_provider_quota_demoted{app=\"claude\",provider=\"p\",source=\"balance\"} 1",
            "ccswitch_shadow_similarity{app=\"claude\",candidate=\"b\"} 0.5",
            "ccswitch_shadow_cost_usd_total{app=\"claude\",candidate=\"b\",side=\"shadow\"} 0.2",
            "ccswitch_inbound_key_spend_usd{key=\"laptop\",key_id=\"k1\",period=\"monthly\"} 1.5",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
        let empty = render(&RoutingSamples::default());
        super::super::prometheus::tests::validate_exposition(&empty).unwrap();
    }
}

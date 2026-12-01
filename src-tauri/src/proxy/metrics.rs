//! Prometheus / OpenMetrics text endpoint (PX-12).
//!
//! `GET /metrics` on the proxy port, **off by default** (`proxy_metrics`
//! setting). The proxy listens on loopback by default; when it is bound to a
//! LAN address every non-loopback client must present the remote-access
//! token ([`crate::proxy::access`]), which applies to this route as well.
//!
//! Counters are in-process (reset when the app restarts) and are fed by the
//! usage logger, so they cover exactly the requests that appear in the
//! request log.

use crate::database::Database;
use crate::error::AppError;
use crate::proxy::circuit_breaker::CircuitState;
use crate::proxy::usage::logger::RequestLog;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Mutex;

pub const METRICS_SETTINGS_KEY: &str = "proxy_metrics";

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MetricsSettings {
    pub enabled: bool,
}

pub fn load_settings(db: &Database) -> MetricsSettings {
    crate::services::usage_controls::load_json(db, METRICS_SETTINGS_KEY)
}

pub fn save_settings(
    db: &Database,
    settings: &MetricsSettings,
) -> Result<MetricsSettings, AppError> {
    crate::services::usage_controls::save_json(db, METRICS_SETTINGS_KEY, settings)?;
    Ok(settings.clone())
}

/// `GET /metrics` (404 while disabled).
pub(crate) async fn handle_metrics(
    axum::extract::State(state): axum::extract::State<crate::proxy::server::ProxyState>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if !load_settings(&state.db).enabled {
        return (http::StatusCode::NOT_FOUND, "metrics endpoint is disabled").into_response();
    }
    let breakers = state.provider_router.breaker_states().await;
    (
        http::StatusCode::OK,
        [(
            http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        render(&breakers),
    )
        .into_response()
}

/// Latency histogram buckets in seconds.
const LATENCY_BUCKETS: [f64; 12] = [
    0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 20.0, 30.0, 60.0, 120.0, 300.0,
];

#[derive(Default, Clone)]
struct Histogram {
    buckets: [u64; LATENCY_BUCKETS.len()],
    count: u64,
    sum: f64,
}

impl Histogram {
    fn observe(&mut self, seconds: f64) {
        for (i, le) in LATENCY_BUCKETS.iter().enumerate() {
            if seconds <= *le {
                self.buckets[i] += 1;
            }
        }
        self.count += 1;
        self.sum += seconds;
    }
}

type AppProvider = (String, String);

#[derive(Default)]
struct Registry {
    requests: BTreeMap<(String, String, String), u64>,
    errors: BTreeMap<AppProvider, u64>,
    cache_hits: BTreeMap<AppProvider, u64>,
    latency: BTreeMap<AppProvider, Histogram>,
    tokens: BTreeMap<(String, String, &'static str), u64>,
    cost: BTreeMap<AppProvider, f64>,
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    let mut guard = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Registry::default))
}

/// Record one usage-log row.
pub fn observe_request_log(log: &RequestLog) {
    let key = (log.app_type.clone(), log.provider_id.clone());
    let status = log.status_code.to_string();
    let cost = log
        .cost
        .as_ref()
        .and_then(|c| c.total_cost.to_string().parse::<f64>().ok())
        .unwrap_or(0.0);
    let cache_hit =
        log.extras.request_tag.as_deref() == Some(crate::proxy::request_meta::TAG_CACHE_HIT);
    with_registry(|r| {
        *r.requests
            .entry((key.0.clone(), key.1.clone(), status))
            .or_default() += 1;
        if log.status_code >= 400 || log.error_message.is_some() {
            *r.errors.entry(key.clone()).or_default() += 1;
        }
        if cache_hit {
            *r.cache_hits.entry(key.clone()).or_default() += 1;
        }
        r.latency
            .entry(key.clone())
            .or_default()
            .observe(log.latency_ms as f64 / 1000.0);
        for (kind, n) in [
            ("input", log.usage.input_tokens),
            ("output", log.usage.output_tokens),
            ("cache_read", log.usage.cache_read_tokens),
            ("cache_creation", log.usage.cache_creation_tokens),
        ] {
            if n > 0 {
                *r.tokens
                    .entry((key.0.clone(), key.1.clone(), kind))
                    .or_default() += n as u64;
            }
        }
        *r.cost.entry(key).or_default() += cost;
    });
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    *REGISTRY.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Escape a label value (`\`, `"` and newlines).
fn esc(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn fmt_f64(v: f64) -> String {
    if v.is_finite() {
        format!("{v}")
    } else {
        "0".to_string()
    }
}

fn header(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} {kind}");
}

/// Render the exposition text. `breakers` are `(app:provider, state)`.
pub fn render(breakers: &[(String, CircuitState)]) -> String {
    let mut out = String::new();
    with_registry(|r| {
        header(
            &mut out,
            "cc_switch_requests_total",
            "counter",
            "Proxied requests by app, provider and HTTP status.",
        );
        for ((app, provider, status), n) in &r.requests {
            let _ = writeln!(
                out,
                "cc_switch_requests_total{{app=\"{}\",provider=\"{}\",status=\"{}\"}} {n}",
                esc(app),
                esc(provider),
                esc(status)
            );
        }
        header(
            &mut out,
            "cc_switch_request_errors_total",
            "counter",
            "Proxied requests that failed (status >= 400).",
        );
        for ((app, provider), n) in &r.errors {
            let _ = writeln!(
                out,
                "cc_switch_request_errors_total{{app=\"{}\",provider=\"{}\"}} {n}",
                esc(app),
                esc(provider)
            );
        }
        header(
            &mut out,
            "cc_switch_cache_hits_total",
            "counter",
            "Requests answered from the response cache.",
        );
        for ((app, provider), n) in &r.cache_hits {
            let _ = writeln!(
                out,
                "cc_switch_cache_hits_total{{app=\"{}\",provider=\"{}\"}} {n}",
                esc(app),
                esc(provider)
            );
        }
        header(
            &mut out,
            "cc_switch_request_duration_seconds",
            "histogram",
            "End-to-end request latency in seconds.",
        );
        for ((app, provider), h) in &r.latency {
            let labels = format!("app=\"{}\",provider=\"{}\"", esc(app), esc(provider));
            for (i, le) in LATENCY_BUCKETS.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "cc_switch_request_duration_seconds_bucket{{{labels},le=\"{le}\"}} {}",
                    h.buckets[i]
                );
            }
            let _ = writeln!(
                out,
                "cc_switch_request_duration_seconds_bucket{{{labels},le=\"+Inf\"}} {}",
                h.count
            );
            let _ = writeln!(
                out,
                "cc_switch_request_duration_seconds_sum{{{labels}}} {}",
                fmt_f64(h.sum)
            );
            let _ = writeln!(
                out,
                "cc_switch_request_duration_seconds_count{{{labels}}} {}",
                h.count
            );
        }
        header(
            &mut out,
            "cc_switch_tokens_total",
            "counter",
            "Tokens by app, provider and kind.",
        );
        for ((app, provider, kind), n) in &r.tokens {
            let _ = writeln!(
                out,
                "cc_switch_tokens_total{{app=\"{}\",provider=\"{}\",kind=\"{kind}\"}} {n}",
                esc(app),
                esc(provider)
            );
        }
        header(
            &mut out,
            "cc_switch_cost_usd_total",
            "counter",
            "Estimated cost in USD by app and provider.",
        );
        for ((app, provider), v) in &r.cost {
            let _ = writeln!(
                out,
                "cc_switch_cost_usd_total{{app=\"{}\",provider=\"{}\"}} {}",
                esc(app),
                esc(provider),
                fmt_f64(*v)
            );
        }
    });
    header(
        &mut out,
        "cc_switch_circuit_breaker_state",
        "gauge",
        "Circuit breaker state (0 closed, 1 half-open, 2 open).",
    );
    for (key, state) in breakers {
        let (app, provider) = key.split_once(':').unwrap_or(("", key.as_str()));
        let v = match state {
            CircuitState::Closed => 0,
            CircuitState::HalfOpen => 1,
            CircuitState::Open => 2,
        };
        let _ = writeln!(
            out,
            "cc_switch_circuit_breaker_state{{app=\"{}\",provider=\"{}\"}} {v}",
            esc(app),
            esc(provider)
        );
    }
    header(
        &mut out,
        "cc_switch_shadow_dropped_total",
        "counter",
        "Shadow duplicates dropped because the shadow queue was full.",
    );
    let _ = writeln!(
        out,
        "cc_switch_shadow_dropped_total {}",
        crate::proxy::side_request::shadow_dropped_count()
    );
    out
}

/// Minimal checker for the text exposition format (the rules
/// `promtool check metrics` enforces that apply to this output): every
/// sample belongs to a declared family, HELP/TYPE appear once and before the
/// samples, metric and label names are valid, histograms have cumulative
/// buckets ending in `+Inf` that match `_count`.
#[cfg(test)]
pub(crate) fn check_exposition(text: &str) -> Result<(), String> {
    use std::collections::{HashMap, HashSet};
    let valid_name = |n: &str| {
        let mut chars = n.chars();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == ':')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
    };
    let mut types: HashMap<String, String> = HashMap::new();
    let mut helps: HashSet<String> = HashSet::new();
    let mut seen_samples: HashSet<String> = HashSet::new();
    let mut buckets: HashMap<String, Vec<(f64, f64)>> = HashMap::new();
    let mut counts: HashMap<String, f64> = HashMap::new();
    for line in text.lines() {
        if line.is_empty() {
            return Err("empty line".into());
        }
        if let Some(rest) = line.strip_prefix("# HELP ") {
            let name = rest.split(' ').next().unwrap_or("");
            if !helps.insert(name.to_string()) {
                return Err(format!("duplicate HELP {name}"));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# TYPE ") {
            let mut it = rest.split(' ');
            let name = it.next().unwrap_or("").to_string();
            let kind = it.next().unwrap_or("").to_string();
            if !["counter", "gauge", "histogram", "summary", "untyped"].contains(&kind.as_str()) {
                return Err(format!("bad TYPE {kind}"));
            }
            if types.insert(name.clone(), kind).is_some() {
                return Err(format!("duplicate TYPE {name}"));
            }
            if name.ends_with("_total") && types[&name] != "counter" {
                return Err(format!("{name}: _total suffix on a non-counter"));
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (series, value) = line
            .rsplit_once(' ')
            .ok_or_else(|| format!("no value: {line}"))?;
        let value: f64 = value.parse().map_err(|_| format!("bad value: {line}"))?;
        let (name, labels) = match series.split_once('{') {
            Some((n, l)) => (
                n,
                l.strip_suffix('}')
                    .ok_or_else(|| format!("unterminated labels: {line}"))?,
            ),
            None => (series, ""),
        };
        if !valid_name(name) {
            return Err(format!("bad metric name {name}"));
        }
        let family = ["_bucket", "_sum", "_count"]
            .iter()
            .find_map(|s| {
                name.strip_suffix(s)
                    .filter(|base| types.get(*base).map(String::as_str) == Some("histogram"))
            })
            .unwrap_or(name);
        if !types.contains_key(family) {
            return Err(format!("sample before TYPE: {name}"));
        }
        let mut le = None;
        let mut other_labels = Vec::new();
        if !labels.is_empty() {
            // label="value" pairs; values may contain escaped quotes.
            let mut rest = labels;
            while !rest.is_empty() {
                let (lname, after) = rest
                    .split_once("=\"")
                    .ok_or_else(|| format!("bad label in {line}"))?;
                if !valid_name(lname) || lname.starts_with("__") {
                    return Err(format!("bad label name {lname}"));
                }
                let mut end = None;
                let mut escaped = false;
                for (i, c) in after.char_indices() {
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        end = Some(i);
                        break;
                    }
                }
                let end = end.ok_or_else(|| format!("unterminated label value in {line}"))?;
                let lvalue = &after[..end];
                if lname == "le" {
                    le = Some(if lvalue == "+Inf" {
                        f64::INFINITY
                    } else {
                        lvalue.parse().map_err(|_| format!("bad le {lvalue}"))?
                    });
                } else {
                    other_labels.push(format!("{lname}={lvalue}"));
                }
                rest = &after[end + 1..];
                rest = rest.strip_prefix(',').unwrap_or(rest);
            }
        }
        let series_key = format!(
            "{name}{{{}}}{}",
            other_labels.join(","),
            le.map(|l| l.to_string()).unwrap_or_default()
        );
        if !seen_samples.insert(series_key) {
            return Err(format!("duplicate series {line}"));
        }
        let group = format!("{family}{{{}}}", other_labels.join(","));
        if name.ends_with("_bucket") && family != name {
            buckets
                .entry(group)
                .or_default()
                .push((le.ok_or("bucket without le")?, value));
        } else if name.ends_with("_count") && family != name {
            counts.insert(group, value);
        }
    }
    for (group, bs) in &buckets {
        let mut prev_le = f64::NEG_INFINITY;
        let mut prev_v = 0.0;
        for (le, v) in bs {
            if *le <= prev_le || *v < prev_v {
                return Err(format!("{group}: buckets not cumulative/ordered"));
            }
            prev_le = *le;
            prev_v = *v;
        }
        if prev_le != f64::INFINITY {
            return Err(format!("{group}: missing +Inf bucket"));
        }
        if counts.get(group) != Some(&prev_v) {
            return Err(format!("{group}: _count does not match +Inf bucket"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::usage::parser::TokenUsage;

    fn log(provider: &str, status: u16, latency_ms: u64) -> RequestLog {
        RequestLog {
            request_id: "r".into(),
            provider_id: provider.into(),
            app_type: "claude".into(),
            model: "m".into(),
            request_model: "m".into(),
            pricing_model: "m".into(),
            usage: TokenUsage {
                input_tokens: 10,
                output_tokens: 3,
                ..Default::default()
            },
            cost: None,
            latency_ms,
            first_token_ms: None,
            status_code: status,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".into(),
            extras: Default::default(),
        }
    }

    #[test]
    #[serial_test::serial]
    fn exposition_is_valid_and_counts_requests() {
        reset_for_tests();
        observe_request_log(&log("mx-p1", 200, 120));
        observe_request_log(&log("mx-p1", 200, 3_000));
        observe_request_log(&log("we\"ird\\p", 502, 40));
        let text = render(&[
            ("claude:mx-p1".into(), CircuitState::Closed),
            ("claude:p2".into(), CircuitState::Open),
        ]);
        check_exposition(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert!(text.contains(
            "cc_switch_requests_total{app=\"claude\",provider=\"mx-p1\",status=\"200\"} 2"
        ));
        assert!(text.contains("provider=\"we\\\"ird\\\\p\""));
        assert!(text.contains(
            "cc_switch_request_errors_total{app=\"claude\",provider=\"we\\\"ird\\\\p\"} 1"
        ));
        assert!(text.contains(
            "cc_switch_request_duration_seconds_bucket{app=\"claude\",provider=\"mx-p1\",le=\"0.25\"} 1"
        ));
        assert!(text.contains(
            "cc_switch_request_duration_seconds_count{app=\"claude\",provider=\"mx-p1\"} 2"
        ));
        assert!(text.contains(
            "cc_switch_tokens_total{app=\"claude\",provider=\"mx-p1\",kind=\"input\"} 20"
        ));
        assert!(text.contains("cc_switch_circuit_breaker_state{app=\"claude\",provider=\"p2\"} 2"));

        // PX-12: CI validates this exposition with `promtool check metrics`.
        if let Ok(path) = std::env::var("CC_SWITCH_METRICS_SAMPLE") {
            std::fs::write(&path, &text).expect("write metrics sample");
        }
    }

    #[test]
    fn checker_rejects_broken_output() {
        assert!(check_exposition("foo 1\n").is_err(), "sample without TYPE");
        assert!(check_exposition("# TYPE a_total gauge\na_total 1\n").is_err());
        let bad_hist = "# TYPE h histogram\nh_bucket{le=\"1\"} 2\nh_bucket{le=\"+Inf\"} 1\nh_sum 1\nh_count 1\n";
        assert!(check_exposition(bad_hist).is_err());
    }

    /// Every sample name `render` can emit (histogram series included).
    fn emitted_metric_names() -> std::collections::BTreeSet<String> {
        reset_for_tests();
        let mut sample = log("p", 200, 10);
        sample.extras.request_tag = Some(crate::proxy::request_meta::TAG_CACHE_HIT.into());
        observe_request_log(&sample);
        observe_request_log(&log("p", 500, 10));
        let text = render(&[("claude:p".into(), CircuitState::Closed)]);
        reset_for_tests();
        text.lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split(['{', ' ']).next())
            .map(str::to_string)
            .collect()
    }

    /// `cc_switch_*` metric names in a PromQL expression (recording-rule
    /// names such as `cc_switch:requests:rate5m` contain `:` and are skipped).
    fn referenced_metrics(expr: &str) -> Vec<String> {
        let re = regex::Regex::new(r"[A-Za-z0-9_:]*cc_switch[A-Za-z0-9_:]*").unwrap();
        re.find_iter(expr)
            .map(|m| m.as_str().to_string())
            .filter(|m| !m.contains(':'))
            .collect()
    }

    fn collect_queries(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (k, v) in map {
                    match (k.as_str(), v) {
                        ("expr" | "query" | "definition", serde_json::Value::String(s)) => {
                            out.push(s.clone())
                        }
                        _ => collect_queries(v, out),
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| collect_queries(v, out)),
            _ => {}
        }
    }

    /// OB-09: every query of the Grafana dashboard (panels and template
    /// variables) references only metrics this module emits.
    #[test]
    #[serial_test::serial]
    fn grafana_dashboard_queries_reference_emitted_metrics() {
        let emitted = emitted_metric_names();
        assert!(emitted.contains("cc_switch_request_duration_seconds_bucket"));
        let dashboard: serde_json::Value =
            serde_json::from_str(include_str!("../../../integrations/grafana/cc-switch.json"))
                .expect("dashboard is valid JSON");
        let mut queries = Vec::new();
        collect_queries(&dashboard["panels"], &mut queries);
        collect_queries(&dashboard["templating"], &mut queries);
        let promql: Vec<&String> = queries.iter().filter(|q| q.contains("cc_switch")).collect();
        assert!(promql.len() >= 12, "{queries:?}");
        for query in promql {
            let names = referenced_metrics(query);
            assert!(!names.is_empty(), "no metric in {query}");
            for name in names {
                assert!(
                    emitted.contains(&name),
                    "dashboard query uses {name}, which metrics.rs does not emit: {query}"
                );
            }
        }
        // Every panel except rows has at least one query.
        for panel in dashboard["panels"].as_array().unwrap() {
            if panel["type"] != "row" {
                let targets = panel["targets"].as_array().map(Vec::len).unwrap_or(0);
                assert!(targets > 0, "panel {} has no query", panel["title"]);
            }
        }
    }

    /// The Prometheus rules (PX-12) are held to the same check.
    #[test]
    #[serial_test::serial]
    fn prometheus_rules_reference_emitted_metrics() {
        let emitted = emitted_metric_names();
        let rules: serde_json::Value = serde_yaml::from_str(include_str!(
            "../../../integrations/prometheus/cc-switch.rules.yml"
        ))
        .expect("rules are valid YAML");
        let mut queries = Vec::new();
        collect_queries(&rules, &mut queries);
        assert!(!queries.is_empty());
        for query in &queries {
            for name in referenced_metrics(query) {
                assert!(emitted.contains(&name), "rules use {name}: {query}");
            }
        }
    }

    #[test]
    fn query_scanner_finds_metric_names() {
        assert_eq!(
            referenced_metrics(
                "sum(rate(cc_switch_requests_total{app=~\"$app\"}[5m])) / cc_switch:requests:rate5m"
            ),
            vec!["cc_switch_requests_total".to_string()]
        );
    }

    #[test]
    fn metrics_are_off_by_default() {
        let db = Database::memory().unwrap();
        assert!(!load_settings(&db).enabled);
    }
}

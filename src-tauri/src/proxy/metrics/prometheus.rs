//! Prometheus text exposition (format 0.0.4) of the proxy metrics (CCS-707).
//!
//! Written by hand instead of through a client crate: the proxy already
//! keeps its own counters (`super::ProxyMetrics`), and the text format is a
//! few lines per family. The output follows what `promtool check metrics`
//! enforces: one `# HELP`/`# TYPE` pair per family, families contiguous,
//! counters end in `_total`, base units (seconds, USD), histograms with
//! cumulative `le` buckets ending in `+Inf` plus `_sum`/`_count`.

use super::{ProxyMetrics, SeriesStats, LATENCY_BUCKETS_S, TTFT_BUCKETS_S};
use std::fmt::Write;

/// Content type of the exposition.
pub const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// State of one circuit breaker at scrape time.
#[derive(Debug, Clone)]
pub struct BreakerSample {
    pub app: String,
    pub provider: String,
    /// `closed`, `open` or `half_open`.
    pub state: &'static str,
}

/// An active cooldown at scrape time (CCS-1002), read from the router's
/// cooldown registry rather than the breaker (a 429 never opens it).
#[derive(Debug, Clone)]
pub struct CooldownSample {
    pub app: String,
    pub provider: String,
    /// `rate_limited` or `quota_exhausted`.
    pub kind: &'static str,
    pub remaining_secs: u64,
}

/// Display name of a provider (`ccswitch_provider_info`).
#[derive(Debug, Clone)]
pub struct ProviderInfo {
    pub app: String,
    pub provider: String,
    pub name: String,
}

const BREAKER_STATES: [&str; 3] = ["closed", "open", "half_open"];

/// Escapes a label value (`\`, `"` and newline).
fn escape_label(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// Escapes HELP text (`\` and newline).
fn escape_help(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\n', "\\n")
}

fn labels(pairs: &[(&str, &str)]) -> String {
    if pairs.is_empty() {
        return String::new();
    }
    let inner: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{k}=\"{}\"", escape_label(v)))
        .collect();
    format!("{{{}}}", inner.join(","))
}

/// Formats a sample value the way Prometheus parses it.
fn value(v: f64) -> String {
    if v.is_infinite() {
        if v > 0.0 { "+Inf" } else { "-Inf" }.to_string()
    } else if v.is_nan() {
        "NaN".to_string()
    } else if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Writes the `# HELP` / `# TYPE` pair of a family to `out`.
pub(super) fn family(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {}", escape_help(help));
    let _ = writeln!(out, "# TYPE {name} {kind}");
}

/// Writes one sample line to `out`.
pub(super) fn sample(out: &mut String, name: &str, pairs: &[(&str, &str)], v: f64) {
    let _ = writeln!(out, "{name}{} {}", labels(pairs), value(v));
}

struct Writer {
    out: String,
}

impl Writer {
    fn family(&mut self, name: &str, kind: &str, help: &str) {
        family(&mut self.out, name, kind, help);
    }

    fn sample(&mut self, name: &str, pairs: &[(&str, &str)], v: f64) {
        sample(&mut self.out, name, pairs, v);
    }

    fn histogram(
        &mut self,
        name: &str,
        pairs: &[(&str, &str)],
        bounds: &[f64],
        hist: &super::Histogram,
    ) {
        let mut cumulative = 0u64;
        for (i, bound) in bounds.iter().enumerate() {
            cumulative += hist.counts.get(i).copied().unwrap_or(0);
            let le = value(*bound);
            let mut with_le = pairs.to_vec();
            with_le.push(("le", &le));
            self.sample(&format!("{name}_bucket"), &with_le, cumulative as f64);
        }
        let mut with_le = pairs.to_vec();
        with_le.push(("le", "+Inf"));
        self.sample(&format!("{name}_bucket"), &with_le, hist.count as f64);
        self.sample(&format!("{name}_sum"), pairs, hist.sum);
        self.sample(&format!("{name}_count"), pairs, hist.count as f64);
    }
}

/// Renders every metric family.
pub fn render(
    metrics: &ProxyMetrics,
    breakers: &[BreakerSample],
    cooldowns: &[CooldownSample],
    providers: &[ProviderInfo],
) -> String {
    let mut w = Writer { out: String::new() };
    let snap = metrics.snapshot();

    let globals: [(&str, &str, u64); 6] = [
        (
            "ccswitch_proxy_requests_received_total",
            "Requests received by the local proxy (all routes).",
            snap.requests,
        ),
        (
            "ccswitch_proxy_attempts_total",
            "Upstream attempts, including failover retries.",
            snap.attempts,
        ),
        (
            "ccswitch_proxy_failovers_total",
            "Times a request moved on to the next provider.",
            snap.failovers,
        ),
        (
            "ccswitch_proxy_breaker_opened_total",
            "Times a provider circuit breaker opened.",
            snap.breaker_opened,
        ),
        (
            "ccswitch_proxy_stream_failures_total",
            "Response streams that failed after the first byte.",
            snap.stream_failures,
        ),
        (
            "ccswitch_proxy_upstream_errors_total",
            "Failed upstream attempts.",
            snap.upstream_errors,
        ),
    ];
    for (name, help, v) in globals {
        w.family(name, "counter", help);
        w.sample(name, &[], v as f64);
    }

    let series = metrics.labelled_series();
    let base = |key: &super::SeriesKey| -> [(&'static str, String); 3] {
        [
            ("app", key.app.clone()),
            ("provider", key.provider.clone()),
            ("model", key.model.clone()),
        ]
    };
    fn as_pairs<'a>(owned: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
        owned.iter().map(|(k, v)| (*k, v.as_str())).collect()
    }

    w.family(
        "ccswitch_requests_total",
        "counter",
        "Proxied requests by app, provider, model and status class.",
    );
    for (key, stats) in &series {
        let owned = base(key);
        let mut classes: Vec<_> = stats.requests.iter().collect();
        classes.sort();
        for (class, count) in classes {
            let mut pairs = as_pairs(&owned);
            pairs.push(("status", class));
            w.sample("ccswitch_requests_total", &pairs, *count as f64);
        }
    }

    w.family(
        "ccswitch_tokens_total",
        "counter",
        "Tokens reported by upstream usage, by type.",
    );
    for (key, stats) in &series {
        let owned = base(key);
        let SeriesStats {
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_creation_tokens,
            ..
        } = stats;
        for (kind, v) in [
            ("input", input_tokens),
            ("output", output_tokens),
            ("cache_read", cache_read_tokens),
            ("cache_creation", cache_creation_tokens),
        ] {
            let mut pairs = as_pairs(&owned);
            pairs.push(("type", kind));
            w.sample("ccswitch_tokens_total", &pairs, *v as f64);
        }
    }

    w.family(
        "ccswitch_cost_usd_total",
        "counter",
        "Estimated cost in US dollars (requests with usage logging enabled).",
    );
    for (key, stats) in &series {
        let owned = base(key);
        w.sample("ccswitch_cost_usd_total", &as_pairs(&owned), stats.cost_usd);
    }

    w.family(
        "ccswitch_request_duration_seconds",
        "histogram",
        "End-to-end request latency.",
    );
    for (key, stats) in &series {
        let owned = base(key);
        w.histogram(
            "ccswitch_request_duration_seconds",
            &as_pairs(&owned),
            &LATENCY_BUCKETS_S,
            &stats.latency,
        );
    }

    w.family(
        "ccswitch_time_to_first_token_seconds",
        "histogram",
        "Time to the first generated token of streamed responses.",
    );
    for (key, stats) in &series {
        if stats.ttft.count == 0 {
            continue;
        }
        let owned = base(key);
        w.histogram(
            "ccswitch_time_to_first_token_seconds",
            &as_pairs(&owned),
            &TTFT_BUCKETS_S,
            &stats.ttft,
        );
    }

    w.family(
        "ccswitch_provider_breaker_state",
        "gauge",
        "Circuit breaker state per provider (1 for the current state).",
    );
    for b in breakers {
        for state in BREAKER_STATES {
            w.sample(
                "ccswitch_provider_breaker_state",
                &[("app", &b.app), ("provider", &b.provider), ("state", state)],
                if b.state == state { 1.0 } else { 0.0 },
            );
        }
    }

    w.family(
        "ccswitch_provider_cooldown",
        "gauge",
        "1 while a provider cools down: skipped after a rate limit (kind rate_limited) or demoted with an exhausted quota (kind quota_exhausted).",
    );
    for c in cooldowns {
        w.sample(
            "ccswitch_provider_cooldown",
            &[("app", &c.app), ("provider", &c.provider), ("kind", c.kind)],
            1.0,
        );
    }
    w.family(
        "ccswitch_provider_cooldown_remaining_seconds",
        "gauge",
        "Seconds left in a provider's active cooldown.",
    );
    for c in cooldowns {
        w.sample(
            "ccswitch_provider_cooldown_remaining_seconds",
            &[("app", &c.app), ("provider", &c.provider), ("kind", c.kind)],
            c.remaining_secs as f64,
        );
    }

    w.family(
        "ccswitch_provider_info",
        "gauge",
        "Display name of each provider id.",
    );
    for p in providers {
        w.sample(
            "ccswitch_provider_info",
            &[
                ("app", &p.app),
                ("provider", &p.provider),
                ("name", &p.name),
            ],
            1.0,
        );
    }

    writer_gauges(&mut w);
    w.out
}

/// The usage writer's queue (CCS-1013): depth and dropped health updates.
fn writer_gauges(w: &mut Writer) {
    use crate::proxy::usage::writer;
    w.family(
        "ccswitch_writer_queue_depth",
        "gauge",
        "Usage, error and health writes waiting for the database writer.",
    );
    w.sample(
        "ccswitch_writer_queue_depth",
        &[],
        writer::queue_depth() as f64,
    );
    w.family(
        "ccswitch_writer_dropped_health_writes_total",
        "counter",
        "Provider health updates skipped because the writer queue was nearly full.",
    );
    w.sample(
        "ccswitch_writer_dropped_health_writes_total",
        &[],
        writer::dropped_health_writes() as f64,
    );
}

/// Only the writer gauges (tests).
#[cfg(test)]
pub(crate) fn render_writer_gauges() -> String {
    let mut w = Writer { out: String::new() };
    writer_gauges(&mut w);
    w.out
}

/// Collects the active cooldowns of every app from the router.
pub fn cooldown_samples(
    router: &crate::proxy::provider_router::ProviderRouter,
) -> Vec<CooldownSample> {
    use crate::proxy::routing::cooldown::CooldownKind;
    let mut out = Vec::new();
    for app in crate::app_config::AppType::all() {
        let app = app.as_str();
        for c in router.list_cooldowns(app) {
            out.push(CooldownSample {
                app: app.to_string(),
                provider: c.provider_id,
                kind: match c.kind {
                    CooldownKind::RateLimited => "rate_limited",
                    CooldownKind::QuotaExhausted => "quota_exhausted",
                },
                remaining_secs: c.remaining_secs,
            });
        }
    }
    out
}

/// Collects breaker samples from the router of a running proxy.
pub async fn breaker_samples(state: &crate::proxy::server::ProxyState) -> Vec<BreakerSample> {
    use crate::proxy::circuit_breaker::CircuitState;
    let mut out = Vec::new();
    for app in crate::app_config::AppType::all() {
        let app = app.as_str();
        let mut stats = state.provider_router.list_circuit_breaker_stats(app).await;
        stats.sort_by(|a, b| a.0.cmp(&b.0));
        for (provider, s) in stats {
            out.push(BreakerSample {
                app: app.to_string(),
                provider,
                state: match s.state {
                    CircuitState::Closed => "closed",
                    CircuitState::Open => "open",
                    CircuitState::HalfOpen => "half_open",
                },
            });
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::RequestObservation;
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// A strict checker for the text format, covering what
    /// `promtool check metrics` (parser + lint) rejects.
    pub(crate) fn validate_exposition(text: &str) -> Result<(), String> {
        let name_re = regex::Regex::new(r"^[a-zA-Z_:][a-zA-Z0-9_:]*$").unwrap();
        let label_re = regex::Regex::new(r"^[a-zA-Z_][a-zA-Z0-9_]*$").unwrap();
        let mut types: HashMap<String, String> = HashMap::new();
        let mut helps: HashSet<String> = HashSet::new();
        let mut finished: HashSet<String> = HashSet::new();
        let mut current: Option<String> = None;
        let mut seen_series: HashSet<String> = HashSet::new();
        // histogram series (labels without le) -> (last le, last count, +Inf count)
        let mut buckets: HashMap<String, (f64, f64, Option<f64>)> = HashMap::new();
        let mut counts: HashMap<String, f64> = HashMap::new();

        if !text.ends_with('\n') {
            return Err("exposition must end with a newline".into());
        }
        for (n, line) in text.lines().enumerate() {
            let at = |m: &str| format!("line {}: {m}: {line}", n + 1);
            if line.is_empty() {
                return Err(at("empty line"));
            }
            if let Some(rest) = line.strip_prefix("# ") {
                let mut parts = rest.splitn(3, ' ');
                let kw = parts.next().unwrap_or("");
                let name = parts.next().unwrap_or("").to_string();
                let arg = parts.next().unwrap_or("");
                if !name_re.is_match(&name) {
                    return Err(at("bad metric name"));
                }
                if current.as_deref() != Some(&name) {
                    if let Some(prev) = current.take() {
                        finished.insert(prev);
                    }
                    if finished.contains(&name) {
                        return Err(at("family is not contiguous"));
                    }
                    current = Some(name.clone());
                }
                match kw {
                    "HELP" => {
                        if arg.is_empty() || !helps.insert(name) {
                            return Err(at("missing or duplicate HELP"));
                        }
                    }
                    "TYPE" => {
                        if !["counter", "gauge", "histogram", "summary", "untyped"].contains(&arg) {
                            return Err(at("bad TYPE"));
                        }
                        if types.insert(name.clone(), arg.to_string()).is_some() {
                            return Err(at("duplicate TYPE"));
                        }
                        // promtool lint: counters end in _total, others don't.
                        if (arg == "counter") != name.ends_with("_total") {
                            return Err(at("counter naming (_total)"));
                        }
                    }
                    _ => return Err(at("unknown comment keyword")),
                }
                continue;
            }
            // Sample: name{labels} value
            let (series, val) = line.rsplit_once(' ').ok_or_else(|| at("no value"))?;
            let v: f64 = match val {
                "+Inf" => f64::INFINITY,
                "-Inf" => f64::NEG_INFINITY,
                "NaN" => f64::NAN,
                other => other.parse().map_err(|_| at("bad value"))?,
            };
            let (name, label_str) = match series.find('{') {
                Some(i) => {
                    if !series.ends_with('}') {
                        return Err(at("unterminated labels"));
                    }
                    (&series[..i], &series[i + 1..series.len() - 1])
                }
                None => (series, ""),
            };
            if !name_re.is_match(name) {
                return Err(at("bad sample name"));
            }
            let family = types
                .keys()
                .filter(|f| {
                    name == f.as_str()
                        || (types[f.as_str()] == "histogram"
                            && [
                                format!("{f}_bucket"),
                                format!("{f}_sum"),
                                format!("{f}_count"),
                            ]
                            .iter()
                            .any(|s| s == name))
                })
                .max_by_key(|f| f.len())
                .cloned()
                .ok_or_else(|| at("sample without TYPE"))?;
            if current.as_deref() != Some(family.as_str()) {
                return Err(at("sample outside its family block"));
            }
            // Parse labels.
            let mut parsed: Vec<(String, String)> = Vec::new();
            let mut rest = label_str;
            while !rest.is_empty() {
                let eq = rest.find("=\"").ok_or_else(|| at("bad label"))?;
                let key = &rest[..eq];
                if !label_re.is_match(key) {
                    return Err(at("bad label name"));
                }
                let mut val = String::new();
                let mut chars = rest[eq + 2..].char_indices();
                let mut end = None;
                while let Some((i, c)) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some((_, '\\')) => val.push('\\'),
                            Some((_, '"')) => val.push('"'),
                            Some((_, 'n')) => val.push('\n'),
                            _ => return Err(at("bad escape")),
                        },
                        '"' => {
                            end = Some(eq + 2 + i + 1);
                            break;
                        }
                        c => val.push(c),
                    }
                }
                let end = end.ok_or_else(|| at("unterminated label value"))?;
                if parsed.iter().any(|(k, _)| k == key) {
                    return Err(at("duplicate label"));
                }
                parsed.push((key.to_string(), val));
                rest = &rest[end..];
                if let Some(r) = rest.strip_prefix(',') {
                    rest = r;
                } else if !rest.is_empty() {
                    return Err(at("garbage after label"));
                }
            }
            let mut sorted = parsed.clone();
            sorted.sort();
            let id = format!("{name}{sorted:?}");
            if !seen_series.insert(id) {
                return Err(at("duplicate series"));
            }
            if types[&family] == "counter" && (v.is_nan() || v < 0.0) {
                return Err(at("negative counter"));
            }
            if types[&family] == "histogram" {
                let without_le: Vec<_> = sorted.iter().filter(|(k, _)| k != "le").collect();
                let hid = format!("{family}{without_le:?}");
                if name.ends_with("_bucket") {
                    let le = parsed
                        .iter()
                        .find(|(k, _)| k == "le")
                        .ok_or_else(|| at("bucket without le"))?;
                    let le: f64 = if le.1 == "+Inf" {
                        f64::INFINITY
                    } else {
                        le.1.parse().map_err(|_| at("bad le"))?
                    };
                    let entry = buckets.entry(hid).or_insert((f64::NEG_INFINITY, 0.0, None));
                    if le <= entry.0 || v < entry.1 {
                        return Err(at("buckets not cumulative/ascending"));
                    }
                    *entry = (le, v, le.is_infinite().then_some(v));
                } else if name.ends_with("_count") {
                    counts.insert(hid, v);
                }
            }
        }
        for (hid, (_, _, inf)) in &buckets {
            let inf = inf.ok_or_else(|| format!("{hid}: no +Inf bucket"))?;
            match counts.get(hid) {
                Some(c) if *c == inf => {}
                _ => return Err(format!("{hid}: _count does not match +Inf bucket")),
            }
        }
        Ok(())
    }

    fn sample_metrics() -> ProxyMetrics {
        let m = ProxyMetrics::default();
        m.request_started();
        m.attempt();
        m.observe_request(&RequestObservation {
            app: "claude",
            provider: "p\"1\\x\nz",
            model: "test-model",
            status_code: 200,
            latency_ms: 1200,
            first_token_ms: Some(250),
            input_tokens: 100,
            output_tokens: 20,
            cache_read_tokens: 80,
            cache_creation_tokens: 0,
            local_error: false,
        });
        m.observe_request(&RequestObservation {
            app: "codex",
            provider: "p2",
            model: "other-model",
            status_code: 503,
            latency_ms: 40,
            ..Default::default()
        });
        m.add_cost("claude", "p\"1\\x\nz", "test-model", 0.0123);
        m
    }

    #[test]
    fn exposition_passes_the_promtool_rules() {
        let text = render(
            &sample_metrics(),
            &[
                BreakerSample {
                    app: "claude".into(),
                    provider: "p1".into(),
                    state: "open",
                },
                BreakerSample {
                    app: "codex".into(),
                    provider: "p2".into(),
                    state: "closed",
                },
            ],
            &[
                CooldownSample {
                    app: "claude".into(),
                    provider: "p1".into(),
                    kind: "rate_limited",
                    remaining_secs: 30,
                },
                CooldownSample {
                    app: "codex".into(),
                    provider: "p2".into(),
                    kind: "quota_exhausted",
                    remaining_secs: 600,
                },
            ],
            &[ProviderInfo {
                app: "claude".into(),
                provider: "p1".into(),
                name: "My \"Provider\"".into(),
            }],
        );
        validate_exposition(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert!(text.contains(
            "ccswitch_requests_total{app=\"claude\",provider=\"p\\\"1\\\\x\\nz\",model=\"test-model\",status=\"2xx\"} 1"
        ));
        assert!(text.contains(
            "ccswitch_request_duration_seconds_bucket{app=\"codex\",provider=\"p2\",model=\"other-model\",le=\"+Inf\"} 1"
        ));
        assert!(text.contains(
            "ccswitch_provider_breaker_state{app=\"claude\",provider=\"p1\",state=\"open\"} 1"
        ));
        assert!(text.contains(
            "ccswitch_provider_cooldown{app=\"claude\",provider=\"p1\",kind=\"rate_limited\"} 1"
        ));
        assert!(text.contains(
            "ccswitch_provider_cooldown_remaining_seconds{app=\"codex\",provider=\"p2\",kind=\"quota_exhausted\"} 600"
        ));
        assert!(text.contains("ccswitch_cost_usd_total{app=\"claude\""));
        assert!(text.contains("ccswitch_proxy_attempts_total 1"));
        // TTFT only for series that streamed.
        assert!(!text.contains("ccswitch_time_to_first_token_seconds_count{app=\"codex\""));
    }

    #[test]
    fn empty_registry_is_valid() {
        let text = render(&ProxyMetrics::default(), &[], &[], &[]);
        validate_exposition(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    }

    #[test]
    fn validator_rejects_malformed_output() {
        for bad in [
            "# TYPE x counter\nx 1\n",                       // counter without _total
            "# HELP a_total h\n# TYPE a_total counter\na_total{b=\"1} 1\n",
            "# HELP h h\n# TYPE h histogram\nh_bucket{le=\"1\"} 2\nh_bucket{le=\"+Inf\"} 1\nh_sum 1\nh_count 1\n",
            "# HELP a_total h\n# TYPE a_total counter\na_total 1\na_total 2\n",
            "# HELP g h\n# TYPE g gauge\n# HELP f h\n# TYPE f gauge\n# HELP g h\n",
        ] {
            assert!(validate_exposition(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn value_formatting() {
        assert_eq!(value(3.0), "3");
        assert_eq!(value(0.25), "0.25");
        assert_eq!(value(f64::INFINITY), "+Inf");
    }
}

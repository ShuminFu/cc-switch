//! Sample `/metrics` output for `promtool check metrics` in CI (CCS-1412).
//!
//! The in-crate validator in `proxy::metrics::prometheus` follows promtool's
//! rules; this test writes a realistic exposition (more models than the
//! label cap, escaped label values, breakers, cooldowns, provider names) to
//! `target/metrics.prom`, plus `target/metrics-malformed.prom` with one
//! invalid label name, so the CI step can show that promtool accepts the
//! first and rejects the second.

use crate::proxy::metrics::prometheus::{render, BreakerSample, CooldownSample, ProviderInfo};
use crate::proxy::metrics::{
    ProxyMetrics, RequestObservation, MAX_MODEL_LABELS, OTHER_MODEL_LABEL,
};
use std::path::PathBuf;

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"))
}

fn sample_exposition() -> String {
    let m = ProxyMetrics::default();
    m.request_started();
    m.attempt();
    // Five models past the (per-app) cap: they fold into `other`.
    for i in 0..MAX_MODEL_LABELS + 5 {
        let model = format!("model-{i:02}");
        let provider = if i % 2 == 0 { "p1" } else { "p\"2\\x\ny" };
        m.observe_request(&RequestObservation {
            app: "claude",
            provider,
            model: &model,
            status_code: [200, 429, 503][i % 3],
            latency_ms: 40 + 150 * i as u64,
            first_token_ms: (i % 2 == 0).then_some(90 + 10 * i as u64),
            input_tokens: 100 + i as u64,
            output_tokens: 20,
            cache_read_tokens: 5,
            cache_creation_tokens: 1,
            local_error: false,
        });
        m.add_cost("claude", provider, &model, 0.001 * (i + 1) as f64);
    }
    m.observe_request(&RequestObservation {
        app: "codex",
        provider: "p\"2\\x\ny",
        model: "codex-model",
        status_code: 200,
        latency_ms: 300,
        ..Default::default()
    });
    render(
        &m,
        &[
            BreakerSample {
                app: "claude".into(),
                provider: "p1".into(),
                state: "open",
            },
            BreakerSample {
                app: "codex".into(),
                provider: "p\"2\\x\ny".into(),
                state: "half_open",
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
                provider: "p\"2\\x\ny".into(),
                kind: "quota_exhausted",
                remaining_secs: 600,
            },
        ],
        &[ProviderInfo {
            app: "claude".into(),
            provider: "p1".into(),
            name: "My \"Provider\"\nline two".into(),
        }],
    )
}

#[test]
fn metrics_exposition_fixture_written_for_promtool() {
    let text = sample_exposition();
    assert!(
        text.contains(&format!("model=\"{OTHER_MODEL_LABEL}\"")),
        "models past the label cap fold into `{OTHER_MODEL_LABEL}`"
    );
    assert!(!text.contains(&format!("model=\"model-{:02}\"", MAX_MODEL_LABELS + 4)));

    // An invalid label name (labels may not start with a digit).
    let malformed = text.replacen("model=\"", "0model=\"", 1);
    assert_ne!(malformed, text);

    let dir = target_dir();
    std::fs::create_dir_all(&dir).expect("create target dir");
    std::fs::write(dir.join("metrics.prom"), &text).expect("write metrics.prom");
    std::fs::write(dir.join("metrics-malformed.prom"), &malformed)
        .expect("write metrics-malformed.prom");
}

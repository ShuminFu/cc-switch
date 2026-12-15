//! Thinking 优化器

use super::types::OptimizerConfig;
use serde_json::{json, Value};

/// Smallest `thinking.budget_tokens` the API accepts; it must also stay below
/// `max_tokens`.
const MIN_THINKING_BUDGET: u64 = 1024;

/// The output ceiling assumed for models without a known lower one.
pub(crate) const DEFAULT_MAX_OUTPUT_TOKENS: u64 = 64_000;

/// Claude Opus 4 and 4.1 cap a response at 32k output tokens.
const OPUS_4_MAX_OUTPUT_TOKENS: u64 = 32_000;

/// 根据模型类型自动优化 thinking 配置
///
/// 三路径分发：
/// - skip: haiku 模型直接跳过
/// - adaptive: current adaptive-thinking Claude models use adaptive thinking
/// - legacy: 其他模型注入 enabled thinking + budget_tokens
///
/// An explicit `thinking: {"type": "disabled"}` is kept (CCS-213), except on
/// models that reject it: those get adaptive thinking at low effort.
pub fn optimize(body: &mut Value, config: &OptimizerConfig) {
    if !config.thinking_optimizer {
        return;
    }

    let model = match body.get("model").and_then(|m| m.as_str()) {
        Some(m) => m.to_lowercase(),
        None => return,
    };

    if model.contains("haiku") {
        log::info!("[OPT] thinking: skip(haiku)");
        return;
    }

    let thinking_type = body
        .get("thinking")
        .and_then(|t| t.get("type"))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string());

    if uses_adaptive_thinking(&model) {
        log::info!("[OPT] thinking: adaptive({model})");
        let opted_out = thinking_type.as_deref() == Some("disabled");
        if !opted_out || thinking_cannot_be_disabled(&model) {
            body["thinking"] = json!({"type": "adaptive"});
            // An opt-out the model cannot honor gets the least thinking it
            // accepts, as the Codex bridge does.
            let effort = if opted_out { "low" } else { "max" };
            // Merge into the client's output_config (a format, its own effort).
            match body.get_mut("output_config").and_then(Value::as_object_mut) {
                Some(output_config) => {
                    output_config
                        .entry("effort")
                        .or_insert_with(|| json!(effort));
                }
                None => body["output_config"] = json!({"effort": effort}),
            }
        }
        append_beta(body, "context-1m-2025-08-07");
        return;
    }

    // legacy path
    log::info!("[OPT] thinking: legacy({model})");

    let max_tokens = body
        .get("max_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(16384);

    match thinking_type.as_deref() {
        Some("disabled") => {}
        // budget_tokens must be at least 1024 and below max_tokens: no room.
        None | Some("enabled") if max_tokens <= MIN_THINKING_BUDGET => {
            log::info!("[OPT] thinking: skip(max_tokens={max_tokens})");
        }
        None => {
            body["thinking"] = json!({
                "type": "enabled",
                "budget_tokens": thinking_budget(max_tokens, &model)
            });
            append_beta(body, "interleaved-thinking-2025-05-14");
        }
        Some("enabled") => {
            let budget_target = thinking_budget(max_tokens, &model);
            let current_budget = body
                .get("thinking")
                .and_then(|t| t.get("budget_tokens"))
                .and_then(|b| b.as_u64())
                .unwrap_or(0);
            if current_budget < budget_target {
                body["thinking"]["budget_tokens"] = json!(budget_target);
            }
            append_beta(body, "interleaved-thinking-2025-05-14");
        }
        _ => {
            append_beta(body, "interleaved-thinking-2025-05-14");
        }
    }
}

/// The largest budget that fits: below `max_tokens` (> 1024) and below the
/// model's output ceiling.
fn thinking_budget(max_tokens: u64, model: &str) -> u64 {
    max_tokens
        .saturating_sub(1)
        .clamp(MIN_THINKING_BUDGET, max_output_tokens(model) - 1)
}

/// The largest `max_tokens` a Claude model accepts, by model family.
pub(crate) fn max_output_tokens(model: &str) -> u64 {
    let normalized = normalize_model_name(model);
    let is_opus_4_or_4_1 = normalized.contains("opus-4-1")
        || normalized.find("opus-4").is_some_and(|pos| {
            let rest = &normalized[pos + "opus-4".len()..];
            rest.is_empty()
                || rest.starts_with("-0")
                || rest.starts_with("-20")
                || rest.starts_with("-v")
                || rest.starts_with(['@', ':'])
        });
    if is_opus_4_or_4_1 {
        OPUS_4_MAX_OUTPUT_TOKENS
    } else {
        DEFAULT_MAX_OUTPUT_TOKENS
    }
}

pub(crate) fn uses_adaptive_thinking(model: &str) -> bool {
    let normalized = normalize_model_name(model);
    [
        "fable-5",
        "mythos-5",
        "mythos-preview",
        "sonnet-5",
        "opus-4-8",
        "opus-4-7",
        "opus-4-6",
        "sonnet-4-6",
    ]
    .iter()
    .any(|needle| normalized.contains(needle))
}

/// Models where omitting `thinking` still leaves adaptive thinking enabled.
pub(crate) fn adaptive_thinking_is_default(model: &str) -> bool {
    let normalized = normalize_model_name(model);
    ["fable-5", "mythos-5", "mythos-preview", "sonnet-5"]
        .iter()
        .any(|needle| normalized.contains(needle))
}

/// Models that reject `thinking: {"type":"disabled"}`.
pub(crate) fn thinking_cannot_be_disabled(model: &str) -> bool {
    let normalized = normalize_model_name(model);
    ["fable-5", "mythos-5"]
        .iter()
        .any(|needle| normalized.contains(needle))
}

fn normalize_model_name(model: &str) -> String {
    model.trim().to_ascii_lowercase().replace(['.', '_'], "-")
}

/// 追加 beta 标识到 anthropic_beta 数组（去重）
fn append_beta(body: &mut Value, beta: &str) {
    match body.get_mut("anthropic_beta") {
        Some(Value::Array(arr)) => {
            if arr.iter().any(|v| v.as_str() == Some(beta)) {
                return;
            }
            arr.push(json!(beta));
        }
        Some(Value::Null) | None => {
            body["anthropic_beta"] = json!([beta]);
        }
        _ => {
            body["anthropic_beta"] = json!([beta]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn enabled_config() -> OptimizerConfig {
        OptimizerConfig {
            enabled: true,
            thinking_optimizer: true,
            cache_injection: true,
        }
    }

    fn disabled_config() -> OptimizerConfig {
        OptimizerConfig {
            enabled: true,
            thinking_optimizer: false,
            cache_injection: true,
        }
    }

    #[test]
    fn test_adaptive_opus_4_8() {
        let mut body = json!({
            "model": "anthropic/claude-opus-4.8",
            "max_tokens": 16384,
            "thinking": {"type": "enabled", "budget_tokens": 8000},
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "adaptive");
        assert!(body["thinking"].get("budget_tokens").is_none());
        assert_eq!(body["output_config"]["effort"], "max");
        let betas = body["anthropic_beta"].as_array().unwrap();
        assert!(betas.iter().any(|v| v == "context-1m-2025-08-07"));
    }

    #[test]
    fn current_generation_models_use_adaptive_thinking() {
        for model in [
            "claude-sonnet-5",
            "anthropic/claude-fable-5",
            "claude-mythos-5",
            "claude-opus-4.8",
        ] {
            assert!(uses_adaptive_thinking(model), "model={model}");
        }
        assert!(adaptive_thinking_is_default("claude-sonnet-5"));
        assert!(thinking_cannot_be_disabled("claude-fable-5"));
        assert!(!thinking_cannot_be_disabled("claude-sonnet-5"));
    }

    #[test]
    fn test_adaptive_opus_4_6() {
        let mut body = json!({
            "model": "anthropic.claude-opus-4-6-20250514-v1:0",
            "max_tokens": 16384,
            "thinking": {"type": "enabled", "budget_tokens": 8000},
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "adaptive");
        assert!(body["thinking"].get("budget_tokens").is_none());
        assert_eq!(body["output_config"]["effort"], "max");
        let betas = body["anthropic_beta"].as_array().unwrap();
        assert!(betas.iter().any(|v| v == "context-1m-2025-08-07"));
    }

    #[test]
    fn test_adaptive_sonnet_4_6() {
        let mut body = json!({
            "model": "anthropic.claude-sonnet-4-6-20250514-v1:0",
            "max_tokens": 16384,
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "adaptive");
        assert!(body["thinking"].get("budget_tokens").is_none());
        assert_eq!(body["output_config"]["effort"], "max");
        let betas = body["anthropic_beta"].as_array().unwrap();
        assert!(betas.iter().any(|v| v == "context-1m-2025-08-07"));
    }

    #[test]
    fn test_legacy_sonnet_4_5_thinking_null() {
        let mut body = json!({
            "model": "anthropic.claude-sonnet-4-5-20250514-v1:0",
            "max_tokens": 16384,
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "enabled");
        assert_eq!(body["thinking"]["budget_tokens"], 16383);
        let betas = body["anthropic_beta"].as_array().unwrap();
        assert!(betas.iter().any(|v| v == "interleaved-thinking-2025-05-14"));
    }

    #[test]
    fn test_legacy_budget_too_small_upgraded() {
        let mut body = json!({
            "model": "anthropic.claude-sonnet-4-5-20250514-v1:0",
            "max_tokens": 16384,
            "thinking": {"type": "enabled", "budget_tokens": 1024},
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "enabled");
        assert_eq!(body["thinking"]["budget_tokens"], 16383);
    }

    #[test]
    fn test_skip_haiku() {
        let mut body = json!({
            "model": "anthropic.claude-haiku-4-5-20250514-v1:0",
            "max_tokens": 8192,
            "messages": [{"role": "user", "content": "hello"}]
        });
        let original = body.clone();

        optimize(&mut body, &enabled_config());

        assert_eq!(body, original);
    }

    #[test]
    fn test_thinking_optimizer_disabled() {
        let mut body = json!({
            "model": "anthropic.claude-opus-4-6-20250514-v1:0",
            "max_tokens": 16384,
            "messages": [{"role": "user", "content": "hello"}]
        });
        let original = body.clone();

        optimize(&mut body, &disabled_config());

        assert_eq!(body, original);
    }

    #[test]
    fn test_adaptive_dedup_beta() {
        let mut body = json!({
            "model": "anthropic.claude-opus-4-6-20250514-v1:0",
            "max_tokens": 16384,
            "anthropic_beta": ["context-1m-2025-08-07"],
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        let betas = body["anthropic_beta"].as_array().unwrap();
        let count = betas
            .iter()
            .filter(|v| v == &&json!("context-1m-2025-08-07"))
            .count();
        assert_eq!(count, 1);
    }

    /// CCS-213: an explicit opt-out is not re-enabled on models that accept
    /// it: legacy, adaptive, and adaptive-by-default models (and haiku, which
    /// the optimizer skips).
    #[test]
    fn test_disabled_thinking_is_kept() {
        for model in [
            "anthropic.claude-sonnet-4-5-20250514-v1:0",
            "anthropic.claude-opus-4-6-20250514-v1:0",
            "claude-sonnet-5",
            "claude-mythos-preview",
            "claude-haiku-4-5",
        ] {
            let mut body = json!({
                "model": model,
                "max_tokens": 8192,
                "thinking": {"type": "disabled"},
                "messages": [{"role": "user", "content": "hello"}]
            });

            optimize(&mut body, &enabled_config());

            assert_eq!(body["thinking"], json!({"type": "disabled"}), "{model}");
            assert!(body.get("output_config").is_none(), "{model}");
        }
    }

    /// CCS-213 follow-up: models that reject `disabled` get adaptive thinking at
    /// low effort instead of a request the upstream refuses; a client effort stays.
    #[test]
    fn test_disabled_thinking_on_models_that_require_thinking() {
        for model in ["anthropic/claude-fable-5", "claude-mythos-5"] {
            let mut body = json!({
                "model": model,
                "max_tokens": 8192,
                "thinking": {"type": "disabled"},
                "messages": [{"role": "user", "content": "hello"}]
            });

            optimize(&mut body, &enabled_config());

            assert_eq!(body["thinking"], json!({"type": "adaptive"}), "{model}");
            assert_eq!(body["output_config"], json!({"effort": "low"}), "{model}");

            let mut body = json!({
                "model": model,
                "max_tokens": 8192,
                "thinking": {"type": "disabled"},
                "output_config": {"effort": "medium"},
                "messages": [{"role": "user", "content": "hello"}]
            });

            optimize(&mut body, &enabled_config());

            assert_eq!(body["thinking"], json!({"type": "adaptive"}), "{model}");
            assert_eq!(
                body["output_config"],
                json!({"effort": "medium"}),
                "{model}"
            );
        }
    }

    /// CCS-213: max_tokens at or below 1024 leaves no room for the minimum
    /// budget, so thinking is not enabled and no budget below 1024 appears.
    #[test]
    fn test_small_max_tokens_never_gets_a_budget_below_1024() {
        for thinking in [
            None,
            Some(json!({"type": "enabled", "budget_tokens": 1024})),
        ] {
            let mut body = json!({
                "model": "claude-opus-4-1",
                "max_tokens": 512,
                "messages": [{"role": "user", "content": "hello"}]
            });
            if let Some(thinking) = thinking.clone() {
                body["thinking"] = thinking;
            }

            optimize(&mut body, &enabled_config());

            assert_eq!(body.get("thinking").cloned(), thinking);
        }
    }

    /// CCS-213: the budget stays below the model's output ceiling.
    #[test]
    fn test_legacy_budget_is_capped_by_the_model_output_limit() {
        let mut body = json!({
            "model": "anthropic.claude-opus-4-1-20250805-v1:0",
            "max_tokens": 64000,
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["budget_tokens"], 31999);
    }

    #[test]
    fn test_max_output_tokens_by_family() {
        for model in [
            "claude-opus-4-1",
            "claude-opus-4-1-20250805",
            "anthropic.claude-opus-4-1-20250805-v1:0",
            "claude-opus-4-0",
            "claude-opus-4-20250514",
            "us.anthropic.claude-opus-4-20250514-v1:0",
            "claude-opus-4@20250514",
            "anthropic/claude-opus-4.1",
        ] {
            assert_eq!(max_output_tokens(model), 32_000, "{model}");
        }
        for model in [
            "claude-opus-4-5-20251101",
            "claude-opus-4-6",
            "claude-sonnet-4-20250514",
            "anthropic.claude-sonnet-4-5-20250929-v1:0",
            "claude-3-7-sonnet-20250219",
        ] {
            assert_eq!(
                max_output_tokens(model),
                DEFAULT_MAX_OUTPUT_TOKENS,
                "{model}"
            );
        }
    }

    /// CCS-213: the adaptive path merges into the client's output_config.
    #[test]
    fn test_adaptive_keeps_the_client_output_config() {
        let format = json!({"type": "json_schema", "schema": {"type": "object"}});
        let mut body = json!({
            "model": "anthropic.claude-opus-4-6-20250514-v1:0",
            "max_tokens": 16384,
            "output_config": {"format": format.clone()},
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "adaptive");
        assert_eq!(body["output_config"]["format"], format);
        assert_eq!(body["output_config"]["effort"], "max");

        let mut body = json!({
            "model": "anthropic.claude-opus-4-6-20250514-v1:0",
            "max_tokens": 16384,
            "output_config": {"effort": "low"},
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["output_config"], json!({"effort": "low"}));
    }

    #[test]
    fn test_legacy_default_max_tokens() {
        let mut body = json!({
            "model": "anthropic.claude-sonnet-4-5-20250514-v1:0",
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        assert_eq!(body["thinking"]["type"], "enabled");
        assert_eq!(body["thinking"]["budget_tokens"], 16383);
    }

    #[test]
    fn test_append_beta_null_field() {
        let mut body = json!({
            "model": "anthropic.claude-opus-4-6-20250514-v1:0",
            "anthropic_beta": null,
            "messages": [{"role": "user", "content": "hello"}]
        });

        optimize(&mut body, &enabled_config());

        let betas = body["anthropic_beta"].as_array().unwrap();
        assert!(betas.iter().any(|v| v == "context-1m-2025-08-07"));
    }
}

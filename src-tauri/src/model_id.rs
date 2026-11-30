//! Model-id normalization in one place (CCS-603).
//!
//! Model ids reach CC Switch in many spellings: with a provider namespace
//! (`anthropic/…`, `openai.…`, Bedrock `…-v1:0`), as Gemini resource names
//! (`models/…`), with date suffixes, with a reasoning-effort suffix, and with
//! Claude Code's local `[1m]` context marker. Every caller that compares,
//! prices or forwards a model id goes through the helpers below instead of
//! re-implementing the same string surgery.

/// Claude Code's local "1M context" capability marker (`claude-…[1m]`).
/// Upstream APIs do not accept it; it is stripped before forwarding.
pub const CONTEXT_MARKER: &str = "[1m]";

/// Whether `model` ends with the `[1m]` marker (case-insensitive, trailing
/// whitespace ignored).
pub fn has_context_marker(model: &str) -> bool {
    let trimmed = model.trim_end();
    let marker = CONTEXT_MARKER.as_bytes();
    let bytes = trimmed.as_bytes();
    bytes.len() >= marker.len() && bytes[bytes.len() - marker.len()..].eq_ignore_ascii_case(marker)
}

/// `model` without a trailing `[1m]` marker (case-insensitive). Returns
/// `model` unchanged when it carries no marker.
pub fn strip_context_marker(model: &str) -> &str {
    if has_context_marker(model) {
        let trimmed = model.trim_end();
        return trimmed[..trimmed.len() - CONTEXT_MARKER.len()].trim_end();
    }
    model
}

/// Last path segment of a namespaced id (`openrouter/anthropic/x` → `x`).
pub fn tail(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// Gemini resource-name form → bare id: strips a leading `/` and `models/`
/// (`models/gemini-2.5-pro` → `gemini-2.5-pro`), so the id can be put into
/// `/v1beta/models/{model}:generateContent`.
pub fn strip_models_prefix(model: &str) -> &str {
    let trimmed = model.strip_prefix('/').unwrap_or(model);
    trimmed.strip_prefix("models/").unwrap_or(trimmed)
}

/// Comparison form: trimmed, `models/` prefix removed, lowercase, no `[1m]`
/// marker. Namespaces are kept (compare [`tail`]s to ignore them).
pub fn normalize(model: &str) -> String {
    let mut normalized = model
        .trim()
        .trim_start_matches("models/")
        .trim()
        .to_ascii_lowercase();
    if let Some(stripped) = normalized.strip_suffix(CONTEXT_MARKER) {
        normalized = stripped.trim().to_string();
    }
    normalized
}

/// Family form used for substring capability checks: lowercase with `.` and
/// `_` folded to `-` (`claude-opus-4.8` → `claude-opus-4-8`).
pub fn family(model: &str) -> String {
    model.trim().to_ascii_lowercase().replace(['.', '_'], "-")
}

/// Whether two ids name the same model, ignoring case, `models/`, the
/// `[1m]` marker and any namespace on either side.
pub fn same_model(a: &str, b: &str) -> bool {
    let a = normalize(a);
    let b = normalize(b);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let a_tail = tail(&a);
    let b_tail = tail(&b);
    a_tail == b_tail || a == b_tail || a_tail == b
}

/// Pricing form: last path segment, no `:variant`, `@` → `-`, lowercase, no
/// `[1m]` marker.
pub fn normalize_for_pricing(model: &str) -> String {
    let normalized = model
        .rsplit_once('/')
        .map_or(model, |(_, r)| r)
        .split(':')
        .next()
        .unwrap_or(model)
        .trim()
        .replace('@', "-")
        .to_ascii_lowercase();

    normalized
        .trim_end_matches(CONTEXT_MARKER)
        .trim()
        .to_string()
}

/// Placeholder ids that never have a price (empty, `unknown`, `null`, `none`).
pub fn is_placeholder(model: &str) -> bool {
    let normalized = model.trim().to_ascii_lowercase();
    normalized.is_empty() || matches!(normalized.as_str(), "unknown" | "null" | "none")
}

/// The ids to look up in the pricing table for `model`, most specific
/// first: the pricing form, then with namespace, Bedrock version, date and
/// reasoning-effort suffixes removed (and dotted Claude versions dashed).
pub fn pricing_candidates(model: &str) -> Vec<String> {
    let cleaned = normalize_for_pricing(model);
    if is_placeholder(&cleaned) {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    let mut queue = vec![cleaned];

    while let Some(candidate) = queue.pop() {
        if !push_unique_candidate(&mut candidates, candidate.clone()) {
            continue;
        }

        if let Some(stripped) = strip_known_model_namespace(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_claude_desktop_non_anthropic_prefix(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_bedrock_model_version_suffix(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_model_date_suffix(&candidate) {
            queue.push(stripped);
        }
        if let Some(stripped) = strip_reasoning_effort_suffix(&candidate) {
            queue.push(stripped);
        }
        if candidate.starts_with("claude-") && candidate.contains('.') {
            queue.push(candidate.replace('.', "-"));
        }
    }

    candidates
}

fn push_unique_candidate(candidates: &mut Vec<String>, candidate: String) -> bool {
    if candidate.is_empty() || candidates.iter().any(|existing| existing == &candidate) {
        return false;
    }
    candidates.push(candidate);
    true
}

/// `vendor.model` / `…/claude-x` → the bare model.
pub fn strip_known_model_namespace(model_id: &str) -> Option<String> {
    if let Some(pos) = model_id.rfind("claude-") {
        if pos > 0 {
            return Some(model_id[pos..].to_string());
        }
    }

    for marker in [
        "openai.",
        "anthropic.",
        "google.",
        "moonshot.",
        "moonshotai.",
        "bedrock.",
        "global.",
    ] {
        if let Some(stripped) = model_id.strip_prefix(marker) {
            return Some(stripped.to_string());
        }
    }

    None
}

/// Claude Desktop routes non-Anthropic models as `claude-<model>`; this
/// recovers `<model>` for known non-Anthropic families.
pub fn strip_claude_desktop_non_anthropic_prefix(model_id: &str) -> Option<String> {
    const NON_ANTHROPIC_MARKERS: &[&str] = &[
        "abab",
        "ark-code",
        "arctic",
        "astron",
        "codex",
        "command-r",
        "deepseek",
        "doubao",
        "ernie",
        "gemini",
        "gemma",
        "glm",
        "gpt",
        "grok",
        "hermes",
        "hy3",
        "hunyuan",
        "jamba",
        "kimi",
        "lfm",
        "llama",
        "longcat",
        "mercury",
        "mimo",
        "minimax",
        "mistral",
        "mixtral",
        "moonshot",
        "nemotron",
        "nova-",
        "openai",
        "qianfan",
        "qwen",
        "seed-",
        "solar",
        "stepfun",
    ];

    let rest = model_id.strip_prefix("claude-")?;
    NON_ANTHROPIC_MARKERS
        .iter()
        .any(|marker| rest.starts_with(marker))
        .then(|| rest.to_string())
}

/// Bedrock `…-v1` / `…-v2` version suffix.
pub fn strip_bedrock_model_version_suffix(model_id: &str) -> Option<String> {
    let (base, suffix) = model_id.rsplit_once("-v")?;
    (!base.is_empty() && !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        .then(|| base.to_string())
}

/// `-YYYY-MM-DD`, `-YYYYMMDD` or a plausible `-YYMMDD` date suffix.
pub fn strip_model_date_suffix(model_id: &str) -> Option<String> {
    let bytes = model_id.as_bytes();
    if bytes.len() > 11 {
        let start = bytes.len() - 11;
        let suffix = &bytes[start..];
        let is_iso_date = suffix[0] == b'-'
            && suffix[1..5].iter().all(|b| b.is_ascii_digit())
            && suffix[5] == b'-'
            && suffix[6..8].iter().all(|b| b.is_ascii_digit())
            && suffix[8] == b'-'
            && suffix[9..11].iter().all(|b| b.is_ascii_digit());
        if is_iso_date {
            return Some(model_id[..start].to_string());
        }
    }

    let (base, suffix) = model_id.rsplit_once('-')?;
    if base.is_empty() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // 8 位 YYYYMMDD（如 -20250615；OpenAI / Claude / 通义千问等）。
    if suffix.len() == 8 {
        return Some(base.to_string());
    }
    // 6 位 YYMMDD（如 -260628；火山方舟 doubao-seed-*、部分国产厂商）。
    // 6 位比 8 位更易误伤非日期尾巴（如 -123456 的版本号），故额外校验
    // 月 01-12、日 01-31 才剥离；剥不动时退回 None 由上层精确匹配兜底。
    if suffix.len() == 6 {
        let month: u32 = suffix[2..4].parse().unwrap_or(0);
        let day: u32 = suffix[4..6].parse().unwrap_or(0);
        if (1..=12).contains(&month) && (1..=31).contains(&day) {
            return Some(base.to_string());
        }
    }
    None
}

/// `-minimal` / `-low` / `-medium` / `-high` / `-xhigh` reasoning suffix.
pub fn strip_reasoning_effort_suffix(model_id: &str) -> Option<String> {
    for suffix in ["-minimal", "-low", "-medium", "-high", "-xhigh"] {
        if let Some(stripped) = model_id.strip_suffix(suffix) {
            if !stripped.is_empty() {
                return Some(stripped.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;

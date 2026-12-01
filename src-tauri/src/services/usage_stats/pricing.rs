//! Model pricing lookup and model-ID normalization (split out of
//! `usage_stats.rs`, REF-07). Pure functions over a SQLite connection.

use super::*;

pub(crate) fn find_model_pricing(conn: &Connection, model_id: &str) -> Option<ModelPricing> {
    find_model_pricing_row(conn, model_id)
        .ok()
        .flatten()
        .and_then(|(input, output, cache_read, cache_creation)| {
            ModelPricing::from_strings(&input, &output, &cache_read, &cache_creation).ok()
        })
}

pub(crate) fn find_model_pricing_row(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    find_pricing_with(
        model_id,
        |candidate| query_model_pricing_exact(conn, candidate),
        |candidate| query_model_pricing_prefix(conn, candidate),
    )
}

/// Candidate search shared by the SQL lookup and the in-memory price table
/// (PERF-10): every exact candidate first, then prefix matches.
pub(crate) fn find_pricing_with<E>(
    model_id: &str,
    mut exact: impl FnMut(&str) -> Result<Option<(String, String, String, String)>, E>,
    mut prefix: impl FnMut(&str) -> Result<Option<(String, String, String, String)>, E>,
) -> Result<Option<(String, String, String, String)>, E> {
    let candidates = model_pricing_candidates(model_id);
    if candidates.is_empty() {
        return Ok(None);
    }

    for candidate in &candidates {
        if let Some(row) = exact(candidate)? {
            return Ok(Some(row));
        }
    }

    for candidate in &candidates {
        if should_try_pricing_prefix_match(candidate) {
            if let Some(row) = prefix(candidate)? {
                return Ok(Some(row));
            }
        }
    }

    Ok(None)
}

/// PERF-10: escape `LIKE` wildcards (`%`, `_`) and the escape character so a
/// model id matches literally (used with `ESCAPE '\'`).
pub(crate) fn escape_like(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 精准回填的行筛选：log 的任一模型字段归一化后与目标模型的 candidates 相交，
/// 或可按查价层的前缀规则命中目标，即视为相关。镜像 find_model_pricing_row 的
/// 匹配语义，宁可误纳（后续查价会兜底）不可漏筛。
pub(super) fn log_pricing_scope_matches(
    log: &RequestLogDetail,
    target_candidates: &[String],
) -> bool {
    [
        Some(log.model.as_str()),
        log.request_model.as_deref(),
        log.pricing_model.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|field| {
        model_pricing_candidates(field).iter().any(|candidate| {
            target_candidates.iter().any(|target| {
                target == candidate
                    || (should_try_pricing_prefix_match(candidate)
                        && target
                            .strip_prefix(candidate.as_str())
                            .is_some_and(|rest| rest.starts_with('-')))
            })
        })
    })
}

pub(crate) fn is_placeholder_pricing_model(model_id: &str) -> bool {
    let normalized = model_id.trim().to_ascii_lowercase();
    normalized.is_empty() || matches!(normalized.as_str(), "unknown" | "null" | "none")
}

pub(super) fn query_model_pricing_exact(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id = ?1",
        [model_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(crate::tr!("usage.queryPricingFailed", e)))
}

pub(super) fn query_model_pricing_prefix(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    let pattern = format!("{}-%", escape_like(model_id));
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id LIKE ?1 ESCAPE '\\'
         ORDER BY LENGTH(model_id) ASC
         LIMIT 1",
        [pattern],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(crate::tr!("usage.queryPrefixPricingFailed", e)))
}

pub(super) fn model_pricing_candidates(model_id: &str) -> Vec<String> {
    let cleaned = clean_model_id_for_pricing(model_id);
    if is_placeholder_pricing_model(&cleaned) {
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

pub(super) fn clean_model_id_for_pricing(model_id: &str) -> String {
    let normalized = model_id
        .rsplit_once('/')
        .map_or(model_id, |(_, r)| r)
        .split(':')
        .next()
        .unwrap_or(model_id)
        .trim()
        .replace('@', "-")
        .to_ascii_lowercase();

    normalized
        .trim_end_matches(crate::claude_desktop_config::ONE_M_CONTEXT_MARKER)
        .trim()
        .to_string()
}

pub(super) fn push_unique_candidate(candidates: &mut Vec<String>, candidate: String) -> bool {
    if candidate.is_empty() || candidates.iter().any(|existing| existing == &candidate) {
        return false;
    }
    candidates.push(candidate);
    true
}

pub(super) fn strip_known_model_namespace(model_id: &str) -> Option<String> {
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

pub(super) fn strip_claude_desktop_non_anthropic_prefix(model_id: &str) -> Option<String> {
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

pub(super) fn strip_bedrock_model_version_suffix(model_id: &str) -> Option<String> {
    let (base, suffix) = model_id.rsplit_once("-v")?;
    (!base.is_empty() && !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        .then(|| base.to_string())
}

pub(super) fn strip_model_date_suffix(model_id: &str) -> Option<String> {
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

pub(super) fn strip_reasoning_effort_suffix(model_id: &str) -> Option<String> {
    for suffix in ["-minimal", "-low", "-medium", "-high", "-xhigh"] {
        if let Some(stripped) = model_id.strip_suffix(suffix) {
            if !stripped.is_empty() {
                return Some(stripped.to_string());
            }
        }
    }
    None
}

pub(super) fn should_try_pricing_prefix_match(model_id: &str) -> bool {
    let dash_count = model_id.matches('-').count();

    if model_id.starts_with("claude-") {
        return dash_count >= 3;
    }

    if ["o1", "o3", "o4", "o5"]
        .iter()
        .any(|prefix| model_id.starts_with(prefix))
    {
        return dash_count >= 1;
    }

    const PREFIX_MATCH_FAMILIES: &[&str] = &[
        "gpt-",
        "gemini-",
        "deepseek-",
        "qwen-",
        "glm-",
        "kimi-",
        "minimax-",
    ];

    PREFIX_MATCH_FAMILIES
        .iter()
        .any(|prefix| model_id.starts_with(prefix))
        && dash_count >= 2
}

#[cfg(test)]
mod normalization_tests {
    //! REF-07: table tests for the pure model-id normalizers, independent of
    //! the database-backed lookup.
    use super::*;

    #[test]
    fn clean_model_id_for_pricing_table() {
        for (input, expected) in [
            ("anthropic/Claude-Sonnet-4-5", "claude-sonnet-4-5"),
            ("gpt-5:latest", "gpt-5"),
            ("claude-opus-4@20250514", "claude-opus-4-20250514"),
            ("  GPT-4o  ", "gpt-4o"),
            ("claude-sonnet-4-5[1m]", "claude-sonnet-4-5"),
            (
                "us.anthropic.claude-3-5-sonnet-20241022-v2:0",
                "us.anthropic.claude-3-5-sonnet-20241022-v2",
            ),
        ] {
            assert_eq!(clean_model_id_for_pricing(input), expected, "{input}");
        }
    }

    #[test]
    fn strip_known_model_namespace_table() {
        for (input, expected) in [
            ("us.anthropic.claude-3-5-sonnet", Some("claude-3-5-sonnet")),
            ("openai.gpt-5", Some("gpt-5")),
            ("moonshotai.kimi-k2", Some("kimi-k2")),
            ("global.gemini-2.5-pro", Some("gemini-2.5-pro")),
            ("claude-3", None),
            ("gpt-5", None),
        ] {
            assert_eq!(
                strip_known_model_namespace(input).as_deref(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn strip_claude_desktop_non_anthropic_prefix_table() {
        for (input, expected) in [
            ("claude-gpt-5", Some("gpt-5")),
            ("claude-deepseek-v3", Some("deepseek-v3")),
            ("claude-kimi-k2", Some("kimi-k2")),
            ("claude-sonnet-4", None),
            ("gpt-5", None),
        ] {
            assert_eq!(
                strip_claude_desktop_non_anthropic_prefix(input).as_deref(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn strip_bedrock_model_version_suffix_table() {
        for (input, expected) in [
            (
                "claude-3-5-sonnet-20241022-v2",
                Some("claude-3-5-sonnet-20241022"),
            ),
            ("model-vx", None),
            ("claude-v", None),
            ("gpt-5", None),
        ] {
            assert_eq!(
                strip_bedrock_model_version_suffix(input).as_deref(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn strip_model_date_suffix_table() {
        for (input, expected) in [
            ("gpt-4o-2024-08-06", Some("gpt-4o")),
            ("claude-sonnet-4-20250514", Some("claude-sonnet-4")),
            ("doubao-seed-1-6-250615", Some("doubao-seed-1-6")),
            // Six digits that are not a plausible YYMMDD stay.
            ("model-123456", None),
            ("gpt-5", None),
        ] {
            assert_eq!(
                strip_model_date_suffix(input).as_deref(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn strip_reasoning_effort_suffix_table() {
        for (input, expected) in [
            ("gpt-5-high", Some("gpt-5")),
            ("o3-mini-low", Some("o3-mini")),
            ("gpt-5-xhigh", Some("gpt-5")),
            ("gpt-5-minimal", Some("gpt-5")),
            ("-high", None),
            ("gpt-5", None),
        ] {
            assert_eq!(
                strip_reasoning_effort_suffix(input).as_deref(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn model_pricing_candidates_table() {
        assert_eq!(
            model_pricing_candidates("anthropic/claude-sonnet-4-5-20250929-high"),
            vec![
                "claude-sonnet-4-5-20250929-high".to_string(),
                "claude-sonnet-4-5-20250929".to_string(),
                "claude-sonnet-4-5".to_string(),
            ]
        );
        assert_eq!(
            model_pricing_candidates("claude-sonnet-4.5"),
            vec![
                "claude-sonnet-4.5".to_string(),
                "claude-sonnet-4-5".to_string()
            ]
        );
        assert!(model_pricing_candidates("unknown").is_empty());
        assert!(model_pricing_candidates("  ").is_empty());
    }
}

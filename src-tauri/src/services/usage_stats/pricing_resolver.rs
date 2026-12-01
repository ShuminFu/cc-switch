//! 模型定价解析：model_pricing 行、候选模型名归一化与前缀匹配。
//!
//! 从 `services/usage_stats.rs` 拆出（REF-25）。

#[allow(unused_imports)]
use super::*;

/// model_pricing 的一行（金额保持 TEXT，解析在 [`PricingRow::to_model_pricing`]）
#[derive(Debug, Clone)]
pub(crate) struct PricingRow {
    pub input: String,
    pub output: String,
    pub cache_read: String,
    pub cache_creation: String,
    /// 长上下文 / 1 小时缓存分档（USE-11），旧库或未配置时为 None
    pub long_context_threshold: Option<i64>,
    pub long_context_input: Option<String>,
    pub long_context_output: Option<String>,
    pub cache_creation_1h: Option<String>,
}

impl PricingRow {
    const COLUMNS: &'static str = "input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million,
                long_context_threshold, long_context_input_cost_per_million,
                long_context_output_cost_per_million, cache_creation_1h_cost_per_million";

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            input: row.get(0)?,
            output: row.get(1)?,
            cache_read: row.get(2)?,
            cache_creation: row.get(3)?,
            long_context_threshold: row.get(4)?,
            long_context_input: row.get(5)?,
            long_context_output: row.get(6)?,
            cache_creation_1h: row.get(7)?,
        })
    }

    pub fn to_model_pricing(&self) -> Result<ModelPricing, rust_decimal::Error> {
        let parse_opt =
            |v: &Option<String>| -> Result<Option<rust_decimal::Decimal>, rust_decimal::Error> {
                v.as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(rust_decimal::Decimal::from_str)
                    .transpose()
            };
        let mut pricing = ModelPricing::from_strings(
            &self.input,
            &self.output,
            &self.cache_read,
            &self.cache_creation,
        )?;
        pricing.long_context_threshold = self
            .long_context_threshold
            .filter(|t| *t > 0)
            .map(|t| t as u64);
        pricing.long_context_input_cost_per_million = parse_opt(&self.long_context_input)?;
        pricing.long_context_output_cost_per_million = parse_opt(&self.long_context_output)?;
        pricing.cache_creation_1h_cost_per_million = parse_opt(&self.cache_creation_1h)?;
        Ok(pricing)
    }
}

pub(crate) fn find_model_pricing(conn: &Connection, model_id: &str) -> Option<ModelPricing> {
    find_model_pricing_row(conn, model_id)
        .ok()
        .flatten()
        .and_then(|row| row.to_model_pricing().ok())
}

impl crate::database::Database {
    /// [`find_model_pricing_row`] through the generation-keyed read cache
    /// (REF-04). `model_pricing` is a hot table, so any pricing edit, preset
    /// feed apply, sync import, rollback or Backup-API restore invalidates it;
    /// a warm proxy request prices its usage without touching the DB mutex.
    pub(crate) fn find_model_pricing_row_cached(
        &self,
        model_id: &str,
    ) -> Result<Option<PricingRow>, AppError> {
        self.pricing_cache
            .get_or_load(self.read_generation(), model_id.to_string(), || {
                let conn = crate::database::lock_conn!(self.conn);
                find_model_pricing_row(&conn, model_id)
            })
    }
}

pub(crate) fn find_model_pricing_row(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<PricingRow>, AppError> {
    let candidates = model_pricing_candidates(model_id);
    if candidates.is_empty() {
        return Ok(None);
    }

    for candidate in &candidates {
        if let Some(row) = query_model_pricing_exact(conn, candidate)? {
            return Ok(Some(row));
        }
    }

    for candidate in &candidates {
        if should_try_pricing_prefix_match(candidate) {
            if let Some(row) = query_model_pricing_prefix(conn, candidate)? {
                return Ok(Some(row));
            }
        }
    }

    Ok(None)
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

// Every proxied request prices its usage, so these run on the hot path:
// keep the SQL text fixed and the prepared statements cached (REF-04).
fn exact_pricing_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT {} FROM model_pricing WHERE model_id = ?1",
            PricingRow::COLUMNS
        )
    })
}

// `model_id LIKE 'x-%'` cannot use the primary-key index (LIKE is
// case-insensitive by default) and treats `_` in the model name as a wildcard,
// so it scanned the whole table. `'x-' <= model_id < 'x.'` is the same prefix as
// a binary range ('.' is the byte after '-') and is answered from the index.
// Exact matches were already case-sensitive (`model_id = ?1`), and candidates
// are lowercased, so prefix matches are now consistent with them.
fn prefix_pricing_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT {} FROM model_pricing
             WHERE model_id >= ?1 AND model_id < ?2
             ORDER BY LENGTH(model_id) ASC, model_id ASC
             LIMIT 1",
            PricingRow::COLUMNS
        )
    })
}

pub(super) fn query_model_pricing_exact(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<PricingRow>, AppError> {
    conn.prepare_cached(exact_pricing_sql())
        .and_then(|mut stmt| stmt.query_row([model_id], PricingRow::from_row))
        .optional()
        .map_err(|e| AppError::Database(format!("查询模型定价失败: {e}")))
}

pub(super) fn query_model_pricing_prefix(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<PricingRow>, AppError> {
    let lower = format!("{model_id}-");
    let upper = format!("{model_id}.");
    conn.prepare_cached(prefix_pricing_sql())
        .and_then(|mut stmt| stmt.query_row([lower, upper], PricingRow::from_row))
        .optional()
        .map_err(|e| AppError::Database(format!("查询模型前缀定价失败: {e}")))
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

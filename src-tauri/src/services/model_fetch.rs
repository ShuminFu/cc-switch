//! 模型列表获取服务
//!
//! 通过 GET /v1/models（OpenAI 兼容 / Anthropic 原生）或 Gemini 原生
//! `/v1beta/models` 端点获取供应商可用模型列表；鉴权头由供应商适配器生成。
//! 主要面向第三方聚合站（硅基流动、OpenRouter 等），以及把 Anthropic
//! 协议挂在兼容子路径上的官方供应商（DeepSeek、Kimi、智谱 GLM 等）。

use crate::proxy::providers::{AuthInfo, AuthStrategy};
use reqwest::header::{HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// 获取到的模型信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FetchedModel {
    pub id: String,
    pub owned_by: Option<String>,
}

/// 模型列表响应：OpenAI 兼容 / Anthropic 原生用 `data`，Gemini 原生用 `models`。
#[derive(Debug, Deserialize)]
struct ModelsResponse {
    data: Option<Vec<ModelEntry>>,
    /// Gemini 原生列表
    #[serde(default)]
    models: Option<Vec<GeminiModelEntry>>,
    /// Anthropic 分页
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    last_id: Option<String>,
    /// Gemini 分页
    #[serde(default, rename = "nextPageToken")]
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GeminiModelEntry {
    name: String,
    #[serde(default, rename = "supportedGenerationMethods")]
    supported_generation_methods: Vec<String>,
    /// Capability metadata (`inputTokenLimit`, `outputTokenLimit`, CCS-713).
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl ModelsResponse {
    /// Query parameter of the next page, if the response is paginated.
    fn next_query(&self) -> Option<(&'static str, String)> {
        if let Some(token) = self.next_page_token.as_ref().filter(|t| !t.is_empty()) {
            return Some(("pageToken", token.clone()));
        }
        if self.has_more {
            return self.last_id.clone().map(|id| ("after_id", id));
        }
        None
    }

    /// CCS-713: remembers the capability metadata the list reports (context
    /// window, max output, input modalities, tools) for capability-aware
    /// routing, under each provider served by this list (CCS-1316).
    fn record_capabilities(&self, providers: &[String]) {
        use crate::model_capabilities::{record_fetched_for, ModelCapabilities};
        let record = |model: &str, caps: ModelCapabilities| {
            record_fetched_for(None, model, caps);
            for provider in providers {
                record_fetched_for(Some(provider), model, caps);
            }
        };
        for m in self.data.iter().flatten() {
            record(
                &m.id,
                ModelCapabilities::from_value(&serde_json::Value::Object(m.extra.clone())),
            );
        }
        for m in self.models.iter().flatten() {
            record(
                m.name.strip_prefix("models/").unwrap_or(&m.name),
                ModelCapabilities::from_value(&serde_json::Value::Object(m.extra.clone())),
            );
        }
    }

    fn into_models(self) -> Vec<FetchedModel> {
        let listed = self
            .data
            .unwrap_or_default()
            .into_iter()
            .map(|m| FetchedModel {
                id: m.id,
                owned_by: m.owned_by,
            });
        // Gemini: 只保留可用于生成的模型（embedding 等跳过），去掉 `models/` 前缀。
        let gemini = self
            .models
            .unwrap_or_default()
            .into_iter()
            .filter(|m| {
                m.supported_generation_methods.is_empty()
                    || m.supported_generation_methods
                        .iter()
                        .any(|method| method == "generateContent")
            })
            .map(|m| FetchedModel {
                id: m
                    .name
                    .strip_prefix("models/")
                    .unwrap_or(&m.name)
                    .to_string(),
                owned_by: Some("google".to_string()),
            });
        listed.chain(gemini).collect()
    }
}

#[derive(Debug, Deserialize)]
struct ModelEntry {
    id: String,
    owned_by: Option<String>,
    /// Capability metadata, e.g. `context_length`, `architecture`,
    /// `max_input_tokens` (CCS-713).
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

const FETCH_TIMEOUT_SECS: u64 = 15;

/// 404/405 响应体截断长度：避免把几十 KB HTML 404 页整页保留到错误串里。
const ERROR_BODY_MAX_CHARS: usize = 512;

/// 已知的「Anthropic 协议兼容子路径」后缀；按长度降序，最长前缀优先匹配。
/// baseURL 命中这些后缀时，候选列表会追加「剥离后缀再拼 /v1/models / /models」的版本。
const KNOWN_COMPAT_SUFFIXES: &[&str] = &[
    "/api/claudecode",
    "/api/anthropic",
    "/apps/anthropic",
    "/api/coding",
    "/claudecode",
    "/anthropic",
    "/step_plan",
    "/coding",
    "/claude",
];

/// 模型列表端点的协议格式（决定鉴权头与响应形状，CCS-510）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ModelListFormat {
    /// OpenAI 兼容 `GET /v1/models`，`Authorization: Bearer`。
    #[default]
    Openai,
    /// Anthropic 原生 `GET /v1/models`：`x-api-key` + `anthropic-version`，
    /// 401/403 时再以 Bearer 重试（大量中转站只认 Bearer）。
    Anthropic,
    /// Gemini 原生 `GET /v1beta/models`（`x-goog-api-key`），之后回退 OpenAI 兼容候选。
    Gemini,
}

/// Anthropic API version sent with native model-list requests.
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Upper bound on followed pagination pages per endpoint.
const MAX_PAGES: usize = 20;

/// One request shape to try: endpoint + auth strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Attempt {
    url: String,
    strategy: AuthStrategy,
}

/// Auth headers for `strategy`, built by the provider adapters (the same
/// code the proxy uses when forwarding), plus `anthropic-version` for
/// Anthropic-native requests.
fn auth_headers(
    strategy: AuthStrategy,
    api_key: &str,
) -> Result<Vec<(http::HeaderName, http::HeaderValue)>, String> {
    use crate::proxy::providers::{ClaudeAdapter, GeminiAdapter, ProviderAdapter};
    let auth = AuthInfo::new(api_key.to_string(), strategy);
    let mut headers = match strategy {
        AuthStrategy::Google | AuthStrategy::GoogleOAuth => {
            GeminiAdapter::new().get_auth_headers(&auth)
        }
        _ => ClaudeAdapter::new().get_auth_headers(&auth),
    }
    .map_err(|e| e.to_string())?;
    if strategy == AuthStrategy::Anthropic {
        headers.push((
            http::HeaderName::from_static("anthropic-version"),
            http::HeaderValue::from_static(ANTHROPIC_VERSION),
        ));
    }
    Ok(headers)
}

/// Ordered list of (endpoint, auth) attempts for `format`.
fn build_attempts(
    base_url: &str,
    is_full_url: bool,
    models_url_override: Option<&str>,
    format: ModelListFormat,
) -> Result<Vec<Attempt>, String> {
    let openai_candidates = build_models_url_candidates(base_url, is_full_url, models_url_override);
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut push = |url: String, strategy: AuthStrategy| {
        let attempt = Attempt { url, strategy };
        if !attempts.contains(&attempt) {
            attempts.push(attempt);
        }
    };
    match format {
        ModelListFormat::Openai => {
            for url in openai_candidates? {
                push(url, AuthStrategy::Bearer);
            }
        }
        ModelListFormat::Anthropic => {
            for url in openai_candidates? {
                push(url.clone(), AuthStrategy::Anthropic);
                push(url, AuthStrategy::Bearer);
            }
        }
        ModelListFormat::Gemini => {
            for url in build_gemini_models_candidates(base_url, models_url_override)? {
                push(url, AuthStrategy::Google);
            }
            // 第三方 Gemini 中转常只暴露 OpenAI 兼容 /v1/models。
            if let Ok(candidates) = openai_candidates {
                for url in candidates {
                    push(url, AuthStrategy::Bearer);
                }
            }
        }
    }
    Ok(attempts)
}

/// Gemini 原生模型列表端点：`{base}/v1beta/models`；base 已以版本段结尾时为 `{base}/models`。
pub fn build_gemini_models_candidates(
    base_url: &str,
    models_url_override: Option<&str>,
) -> Result<Vec<String>, String> {
    if let Some(raw) = models_url_override {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Ok(vec![trimmed.to_string()]);
        }
    }
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Base URL is empty".to_string());
    }
    let last = trimmed.rsplit('/').next().unwrap_or("");
    if last == "v1beta" || ends_with_version_segment(trimmed) {
        Ok(vec![format!("{trimmed}/models")])
    } else {
        Ok(vec![format!("{trimmed}/v1beta/models")])
    }
}

/// 获取供应商的可用模型列表
///
/// 按 `format` 生成 (端点, 鉴权) 尝试序列，逐个尝试并收集错误：网络错误、
/// 鉴权失败、404/405、其他非 2xx 或无法解析的响应都会继续下一个尝试，
/// 全部失败时返回汇总错误（CCS-510）。
#[cfg_attr(not(test), allow(dead_code))]
pub async fn fetch_models(
    base_url: &str,
    api_key: &str,
    is_full_url: bool,
    models_url_override: Option<&str>,
    user_agent: Option<HeaderValue>,
    format: ModelListFormat,
) -> Result<Vec<FetchedModel>, String> {
    fetch_models_for(
        &[],
        base_url,
        api_key,
        is_full_url,
        models_url_override,
        user_agent,
        format,
    )
    .await
}

/// [`fetch_models`] for the providers `providers` (ids): the capabilities
/// the list reports are learned per provider too (CCS-1316).
pub async fn fetch_models_for(
    providers: &[String],
    base_url: &str,
    api_key: &str,
    is_full_url: bool,
    models_url_override: Option<&str>,
    user_agent: Option<HeaderValue>,
    format: ModelListFormat,
) -> Result<Vec<FetchedModel>, String> {
    if api_key.is_empty() {
        return Err("API Key is required to fetch models".to_string());
    }

    let attempts = build_attempts(base_url, is_full_url, models_url_override, format)?;
    let client = crate::proxy::http_client::get();
    let mut errors: Vec<String> = Vec::new();

    for attempt in &attempts {
        log::debug!(
            "[ModelFetch] Trying endpoint: {} ({:?})",
            attempt.url,
            attempt.strategy
        );
        match fetch_all_pages(&client, attempt, api_key, user_agent.as_ref(), providers).await {
            Ok(mut models) => {
                models.sort_by(|a, b| a.id.cmp(&b.id));
                models.dedup_by(|a, b| a.id == b.id);
                return Ok(models);
            }
            Err(e) => errors.push(format!("{} ({:?}): {e}", attempt.url, attempt.strategy)),
        }
    }

    Err(format!(
        "All candidates failed: {}",
        if errors.is_empty() {
            "no candidates".to_string()
        } else {
            errors.join("; ")
        }
    ))
}

/// Fetch one endpoint, following pagination (Anthropic `has_more`/`last_id`,
/// Gemini `nextPageToken`).
async fn fetch_all_pages(
    client: &reqwest::Client,
    attempt: &Attempt,
    api_key: &str,
    user_agent: Option<&HeaderValue>,
    providers: &[String],
) -> Result<Vec<FetchedModel>, String> {
    let headers = auth_headers(attempt.strategy, api_key)?;
    let mut models = Vec::new();
    let mut query: Vec<(&str, String)> = Vec::new();
    if attempt.strategy == AuthStrategy::Anthropic {
        query.push(("limit", "1000".to_string()));
    }
    for _ in 0..MAX_PAGES {
        let mut request = client
            .get(&attempt.url)
            .query(&query)
            .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS));
        for (name, value) in &headers {
            request = request.header(name.clone(), value.clone());
        }
        // 自定义 User-Agent：部分 /models 端点同样有 UA 白名单（如 Kimi Coding Plan），
        // 与转发 / 检测路径共用同一 UA，避免"代理可用但取模型失败"。
        if let Some(ua) = user_agent {
            request = request.header(USER_AGENT, ua.clone());
        }
        let response = request
            .send()
            .await
            .map_err(|e| format!("Request failed: {e}"))?;
        let status = response.status();
        if !status.is_success() {
            let body = truncate_body(response.text().await.unwrap_or_default());
            return Err(format!("HTTP {status}: {body}"));
        }
        let page: ModelsResponse = response
            .json()
            .await
            .map_err(|e| format!("Failed to parse response: {e}"))?;
        let next = page.next_query();
        page.record_capabilities(providers);
        models.extend(page.into_models());
        match next {
            Some(next) => query = vec![next],
            None => return Ok(models),
        }
        if attempt.strategy == AuthStrategy::Anthropic {
            query.push(("limit", "1000".to_string()));
        }
    }
    Ok(models)
}

/// 构造「模型列表端点」的候选 URL 列表
///
/// 候选顺序：
/// 1. `models_url_override` 非空 → 只返回它
/// 2. baseURL 拼 `/v1/models`；若已以版本段 `/v{N}` 结尾（`/v1`、智谱
///    `/api/coding/paas/v4` 等），版本号已在路径里，改拼 `/models`
/// 3. 版本段非 `/v1`（如 `/v4`）时再追加 `/v1/models` 作为兜底次候选
/// 4. 若 baseURL 命中 [`KNOWN_COMPAT_SUFFIXES`]，剥离后缀再拼 `/v1/models`、`/models`
///
/// 结果已去重且保持首次出现顺序。
pub fn build_models_url_candidates(
    base_url: &str,
    is_full_url: bool,
    models_url_override: Option<&str>,
) -> Result<Vec<String>, String> {
    if let Some(raw) = models_url_override {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Ok(vec![trimmed.to_string()]);
        }
    }

    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Base URL is empty".to_string());
    }

    let mut candidates: Vec<String> = Vec::new();

    if is_full_url {
        if let Some(idx) = trimmed.find("/v1/") {
            candidates.push(format!("{}/v1/models", &trimmed[..idx]));
        } else if let Some(idx) = trimmed.rfind('/') {
            let root = &trimmed[..idx];
            if root.contains("://") && root.len() > root.find("://").unwrap() + 3 {
                candidates.push(format!("{root}/v1/models"));
            }
        }
        if candidates.is_empty() {
            return Err("Cannot derive models endpoint from full URL".to_string());
        }
        return Ok(candidates);
    }

    // baseURL 已以版本段 /v{N} 结尾时（如 `/v1`、智谱 `/api/coding/paas/v4`），
    // OpenAI 惯例的模型端点是 `{base}/models`，不能再补 `/v1`
    // （否则 .../coding/paas/v4/v1/models → 404）。
    if ends_with_version_segment(trimmed) {
        candidates.push(format!("{trimmed}/models"));
        // 版本段非 /v1 时，保留旧的 /v1/models 作为兜底次候选（正确路径已在前）。
        if !trimmed.ends_with("/v1") {
            candidates.push(format!("{trimmed}/v1/models"));
        }
    } else {
        candidates.push(format!("{trimmed}/v1/models"));
    }

    if let Some(stripped) = strip_compat_suffix(trimmed) {
        let root = stripped.trim_end_matches('/');
        if !root.is_empty() && root.contains("://") {
            candidates.push(format!("{root}/v1/models"));
            candidates.push(format!("{root}/models"));
        }
    }

    // 候选最多 3 条，线性去重即可，不值得上 HashSet。
    let mut unique: Vec<String> = Vec::with_capacity(candidates.len());
    for url in candidates {
        if !unique.iter().any(|u| u == &url) {
            unique.push(url);
        }
    }

    Ok(unique)
}

/// 截断响应体到 [`ERROR_BODY_MAX_CHARS`] 字符，避免 HTML 404 页占用错误串。
fn truncate_body(body: String) -> String {
    if body.chars().count() <= ERROR_BODY_MAX_CHARS {
        body
    } else {
        let mut s: String = body.chars().take(ERROR_BODY_MAX_CHARS).collect();
        s.push('…');
        s
    }
}

/// 若 baseURL 以任一已知兼容子路径结尾，返回剥离后的剩余部分；否则 `None`。
///
/// 依赖 [`KNOWN_COMPAT_SUFFIXES`] 按长度降序排列，确保最长前缀优先命中
/// （否则 `/anthropic` 会提前匹配掉 `/api/anthropic` 的场景）。
fn strip_compat_suffix(base_url: &str) -> Option<&str> {
    for suffix in KNOWN_COMPAT_SUFFIXES {
        if base_url.ends_with(*suffix) {
            return Some(&base_url[..base_url.len() - suffix.len()]);
        }
    }
    None
}

/// 判断 baseURL 是否以 OpenAI 风格的版本段 `/v{N}` 结尾（`N` 为一个或多个数字），
/// 例如 `/v1`、`.../paas/v4`。这类 URL 版本号已在路径中，模型端点应为
/// `{base}/models`，不能再补 `/v1`（智谱 Coding Plan 即 `.../coding/paas/v4`）。
fn ends_with_version_segment(url: &str) -> bool {
    let last = url.rsplit('/').next().unwrap_or("");
    last.strip_prefix('v')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_candidates_plain_root() {
        let c = build_models_url_candidates("https://api.siliconflow.cn", false, None).unwrap();
        assert_eq!(c, vec!["https://api.siliconflow.cn/v1/models"]);
    }

    #[test]
    fn test_candidates_trailing_slash() {
        let c = build_models_url_candidates("https://api.example.com/", false, None).unwrap();
        assert_eq!(c, vec!["https://api.example.com/v1/models"]);
    }

    #[test]
    fn test_candidates_with_v1() {
        let c = build_models_url_candidates("https://api.example.com/v1", false, None).unwrap();
        assert_eq!(c, vec!["https://api.example.com/v1/models"]);
    }

    #[test]
    fn test_candidates_zhipu_coding_paas_v4() {
        // 智谱 Coding Plan 端点以 /v4 版本段结尾：模型端点是 {base}/models，
        // 正确路径必须排在 .../v4/v1/models（404）之前。
        let c =
            build_models_url_candidates("https://open.bigmodel.cn/api/coding/paas/v4", false, None)
                .unwrap();
        assert_eq!(
            c,
            vec![
                "https://open.bigmodel.cn/api/coding/paas/v4/models",
                "https://open.bigmodel.cn/api/coding/paas/v4/v1/models",
            ]
        );
    }

    #[test]
    fn test_candidates_zai_coding_paas_v4() {
        let c = build_models_url_candidates("https://api.z.ai/api/coding/paas/v4", false, None)
            .unwrap();
        assert_eq!(
            c,
            vec![
                "https://api.z.ai/api/coding/paas/v4/models",
                "https://api.z.ai/api/coding/paas/v4/v1/models",
            ]
        );
    }

    #[test]
    fn test_ends_with_version_segment() {
        assert!(ends_with_version_segment("https://x.com/v1"));
        assert!(ends_with_version_segment(
            "https://open.bigmodel.cn/api/coding/paas/v4"
        ));
        assert!(ends_with_version_segment("https://x.com/v10"));
        assert!(!ends_with_version_segment("https://x.com/api"));
        assert!(!ends_with_version_segment("https://x.com/vX"));
        assert!(!ends_with_version_segment("https://x.com/models"));
        assert!(!ends_with_version_segment("https://api.siliconflow.cn"));
    }

    #[test]
    fn test_candidates_full_url() {
        let c = build_models_url_candidates(
            "https://proxy.example.com/v1/chat/completions",
            true,
            None,
        )
        .unwrap();
        assert_eq!(c, vec!["https://proxy.example.com/v1/models"]);
    }

    #[test]
    fn test_candidates_empty() {
        assert!(build_models_url_candidates("", false, None).is_err());
    }

    #[test]
    fn test_candidates_override_returns_single() {
        let c = build_models_url_candidates(
            "https://api.deepseek.com/anthropic",
            false,
            Some("https://api.deepseek.com/models"),
        )
        .unwrap();
        assert_eq!(c, vec!["https://api.deepseek.com/models"]);
    }

    #[test]
    fn test_candidates_override_empty_falls_through() {
        let c =
            build_models_url_candidates("https://api.siliconflow.cn", false, Some("   ")).unwrap();
        assert_eq!(c, vec!["https://api.siliconflow.cn/v1/models"]);
    }

    #[test]
    fn test_candidates_deepseek_strip_anthropic() {
        let c =
            build_models_url_candidates("https://api.deepseek.com/anthropic", false, None).unwrap();
        assert_eq!(
            c,
            vec![
                "https://api.deepseek.com/anthropic/v1/models",
                "https://api.deepseek.com/v1/models",
                "https://api.deepseek.com/models",
            ]
        );
    }

    #[test]
    fn test_candidates_zhipu_strip_api_anthropic() {
        let c = build_models_url_candidates("https://open.bigmodel.cn/api/anthropic", false, None)
            .unwrap();
        assert_eq!(
            c,
            vec![
                "https://open.bigmodel.cn/api/anthropic/v1/models",
                "https://open.bigmodel.cn/v1/models",
                "https://open.bigmodel.cn/models",
            ]
        );
    }

    #[test]
    fn test_candidates_bailian_strip_apps_anthropic() {
        let c = build_models_url_candidates(
            "https://dashscope.aliyuncs.com/apps/anthropic",
            false,
            None,
        )
        .unwrap();
        assert_eq!(
            c,
            vec![
                "https://dashscope.aliyuncs.com/apps/anthropic/v1/models",
                "https://dashscope.aliyuncs.com/v1/models",
                "https://dashscope.aliyuncs.com/models",
            ]
        );
    }

    #[test]
    fn test_candidates_stepfun_strip_step_plan() {
        let c =
            build_models_url_candidates("https://api.stepfun.com/step_plan", false, None).unwrap();
        assert_eq!(
            c,
            vec![
                "https://api.stepfun.com/step_plan/v1/models",
                "https://api.stepfun.com/v1/models",
                "https://api.stepfun.com/models",
            ]
        );
    }

    #[test]
    fn test_candidates_doubao_strip_api_coding() {
        let c = build_models_url_candidates(
            "https://ark.cn-beijing.volces.com/api/coding",
            false,
            None,
        )
        .unwrap();
        assert_eq!(
            c,
            vec![
                "https://ark.cn-beijing.volces.com/api/coding/v1/models",
                "https://ark.cn-beijing.volces.com/v1/models",
                "https://ark.cn-beijing.volces.com/models",
            ]
        );
    }

    #[test]
    fn test_candidates_rightcode_strip_claude() {
        let c = build_models_url_candidates("https://www.right.codes/claude", false, None).unwrap();
        assert_eq!(
            c,
            vec![
                "https://www.right.codes/claude/v1/models",
                "https://www.right.codes/v1/models",
                "https://www.right.codes/models",
            ]
        );
    }

    #[test]
    fn test_candidates_longer_suffix_wins() {
        // baseURL 以 /api/anthropic 结尾时，应剥离整个 /api/anthropic，
        // 而不是只剥离 /anthropic（那样会得到残缺的 https://.../api 根）。
        let c = build_models_url_candidates("https://api.z.ai/api/anthropic", false, None).unwrap();
        assert_eq!(
            c,
            vec![
                "https://api.z.ai/api/anthropic/v1/models",
                "https://api.z.ai/v1/models",
                "https://api.z.ai/models",
            ]
        );
    }

    #[test]
    fn test_candidates_no_suffix_no_strip() {
        let c = build_models_url_candidates("https://openrouter.ai/api", false, None).unwrap();
        assert_eq!(c, vec!["https://openrouter.ai/api/v1/models"]);
    }

    #[test]
    fn test_candidates_deduplicate() {
        // 虚构 case：baseURL 就是 "scheme://host"，剥不出子路径，应只有一个候选。
        let c = build_models_url_candidates("https://host.example.com", false, None).unwrap();
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn test_parse_response() {
        let json = r#"{"object":"list","data":[{"id":"gpt-4","object":"model","owned_by":"openai"},{"id":"claude-3-sonnet","object":"model","owned_by":"anthropic"}]}"#;
        let resp: ModelsResponse = serde_json::from_str(json).unwrap();
        let data = resp.data.unwrap();
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].id, "gpt-4");
        assert_eq!(data[0].owned_by.as_deref(), Some("openai"));
        assert_eq!(data[1].id, "claude-3-sonnet");
    }

    #[test]
    fn test_parse_response_no_owned_by() {
        let json = r#"{"object":"list","data":[{"id":"my-model","object":"model"}]}"#;
        let resp: ModelsResponse = serde_json::from_str(json).unwrap();
        let data = resp.data.unwrap();
        assert_eq!(data[0].id, "my-model");
        assert!(data[0].owned_by.is_none());
    }

    #[test]
    fn test_parse_response_empty_data() {
        let json = r#"{"object":"list","data":[]}"#;
        let resp: ModelsResponse = serde_json::from_str(json).unwrap();
        assert!(resp.data.unwrap().is_empty());
    }

    // ── CCS-510: per-format auth and candidate fallback ─────────────────

    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    type Route = Box<dyn Fn(&str) -> Option<(u16, String)> + Send>;

    /// Loopback server: `route(request_lowercase)` returns `(status, body)`,
    /// or `None` to drop the connection without answering (network error).
    /// Records every request (lowercased).
    fn spawn_server(route: Route) -> (String, Arc<Mutex<Vec<String>>>) {
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let request = String::from_utf8_lossy(&buf).to_lowercase();
                record.lock().unwrap().push(request.clone());
                if let Some((status, body)) = route(&request) {
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                }
                // dropping `stream` closes the connection
            }
        });
        (base, seen)
    }

    fn request_line(request: &str) -> &str {
        request.lines().next().unwrap_or("")
    }

    #[tokio::test]
    async fn anthropic_native_list_uses_x_api_key_and_version() {
        let (base, seen) = spawn_server(Box::new(|req| {
            if !req.contains("x-api-key: sk-ant") || req.contains("authorization:") {
                return Some((401, r#"{"type":"error"}"#.to_string()));
            }
            if req.contains("after_id=model-b") {
                return Some((
                    200,
                    r#"{"data":[{"type":"model","id":"model-c","display_name":"C"}],"has_more":false,"first_id":"model-c","last_id":"model-c"}"#
                        .to_string(),
                ));
            }
            Some((
                200,
                r#"{"data":[{"type":"model","id":"model-b","display_name":"B"},{"type":"model","id":"model-a","display_name":"A"}],"has_more":true,"first_id":"model-b","last_id":"model-b"}"#
                    .to_string(),
            ))
        }));
        let models = fetch_models(
            &base,
            "sk-ant",
            false,
            None,
            None,
            ModelListFormat::Anthropic,
        )
        .await
        .unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["model-a", "model-b", "model-c"]);
        let seen = seen.lock().unwrap();
        assert!(
            seen[0].contains("anthropic-version: 2023-06-01"),
            "{}",
            seen[0]
        );
        assert!(request_line(&seen[0]).starts_with("get /v1/models?limit=1000"));
        assert!(request_line(&seen[1]).contains("after_id=model-b"));
    }

    #[tokio::test]
    async fn anthropic_format_falls_back_to_bearer_for_relays() {
        let (base, seen) = spawn_server(Box::new(|req| {
            if req.contains("authorization: bearer sk-relay") {
                Some((
                    200,
                    r#"{"object":"list","data":[{"id":"relay-model","owned_by":"relay"}]}"#
                        .to_string(),
                ))
            } else {
                Some((401, r#"{"error":"bearer only"}"#.to_string()))
            }
        }));
        let models = fetch_models(
            &base,
            "sk-relay",
            false,
            None,
            None,
            ModelListFormat::Anthropic,
        )
        .await
        .unwrap();
        assert_eq!(models[0].id, "relay-model");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("x-api-key: sk-relay"));
        assert!(seen[1].contains("authorization: bearer sk-relay"));
    }

    #[tokio::test]
    async fn openai_compatible_list_uses_bearer() {
        let (base, seen) = spawn_server(Box::new(|req| {
            assert!(req.contains("authorization: bearer sk-oai"), "{req}");
            Some((
                200,
                r#"{"object":"list","data":[{"id":"m2","owned_by":"o"},{"id":"m1"}]}"#.to_string(),
            ))
        }));
        let models = fetch_models(
            &format!("{base}/v1"),
            "sk-oai",
            false,
            None,
            None,
            ModelListFormat::Openai,
        )
        .await
        .unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "m1");
        assert_eq!(models[1].owned_by.as_deref(), Some("o"));
        let seen = seen.lock().unwrap();
        assert!(request_line(&seen[0]).starts_with("get /v1/models "));
        assert!(!seen[0].contains("x-api-key"));
    }

    #[tokio::test]
    async fn gemini_native_list_uses_goog_api_key_and_pages() {
        let (base, seen) = spawn_server(Box::new(|req| {
            assert!(req.contains("x-goog-api-key: g-key"), "{req}");
            assert!(!req.contains("key=g-key"), "key must not leak into the URL");
            if req.contains("pagetoken=next-1") {
                Some((200, r#"{"models":[{"name":"models/text-embedding-x","supportedGenerationMethods":["embedContent"]},{"name":"models/gem-b","supportedGenerationMethods":["generateContent"]}]}"#.to_string()))
            } else {
                Some((200, r#"{"models":[{"name":"models/gem-a","displayName":"A","supportedGenerationMethods":["generateContent","countTokens"]}],"nextPageToken":"next-1"}"#.to_string()))
            }
        }));
        let models = fetch_models(&base, "g-key", false, None, None, ModelListFormat::Gemini)
            .await
            .unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["gem-a", "gem-b"], "embedding-only models are skipped");
        assert_eq!(models[0].owned_by.as_deref(), Some("google"));
        let seen = seen.lock().unwrap();
        assert!(request_line(&seen[0]).starts_with("get /v1beta/models "));
    }

    #[tokio::test]
    async fn network_error_on_one_candidate_tries_the_next() {
        // `/anthropic` base → candidates `/anthropic/v1/models`, `/v1/models`, `/models`.
        // The first connection is dropped (network error); the old code returned
        // immediately, the next candidate must be tried instead.
        let (base, seen) = spawn_server(Box::new(|req| {
            if request_line(req).starts_with("get /anthropic/v1/models") {
                None
            } else {
                Some((200, r#"{"data":[{"id":"after-drop"}]}"#.to_string()))
            }
        }));
        let models = fetch_models(
            &format!("{base}/anthropic"),
            "k",
            false,
            None,
            None,
            ModelListFormat::Openai,
        )
        .await
        .unwrap();
        assert_eq!(models[0].id, "after-drop");
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn all_failures_are_collected() {
        let (base, _) = spawn_server(Box::new(|req| {
            if request_line(req).starts_with("get /anthropic/v1/models") {
                Some((500, "boom".to_string()))
            } else {
                Some((404, "nope".to_string()))
            }
        }));
        let err = fetch_models(
            &format!("{base}/anthropic"),
            "k",
            false,
            None,
            None,
            ModelListFormat::Openai,
        )
        .await
        .unwrap_err();
        assert!(err.contains("HTTP 500"), "{err}");
        assert!(err.contains("HTTP 404"), "{err}");
        assert_eq!(
            err.matches("; ").count(),
            2,
            "three attempts reported: {err}"
        );
    }

    #[test]
    fn gemini_candidates() {
        assert_eq!(
            build_gemini_models_candidates("https://generativelanguage.googleapis.com", None)
                .unwrap(),
            vec!["https://generativelanguage.googleapis.com/v1beta/models"]
        );
        assert_eq!(
            build_gemini_models_candidates(
                "https://generativelanguage.googleapis.com/v1beta/",
                None
            )
            .unwrap(),
            vec!["https://generativelanguage.googleapis.com/v1beta/models"]
        );
        assert_eq!(
            build_gemini_models_candidates("https://x", Some("https://x/custom")).unwrap(),
            vec!["https://x/custom"]
        );
    }

    #[test]
    fn auth_headers_follow_the_provider_adapters() {
        let names = |s: AuthStrategy| -> Vec<String> {
            auth_headers(s, "k")
                .unwrap()
                .into_iter()
                .map(|(n, _)| n.to_string())
                .collect()
        };
        assert_eq!(
            names(AuthStrategy::Anthropic),
            ["x-api-key", "anthropic-version"]
        );
        assert_eq!(names(AuthStrategy::Bearer), ["authorization"]);
        assert_eq!(names(AuthStrategy::Google), ["x-goog-api-key"]);
        assert!(auth_headers(AuthStrategy::Bearer, "bad\nkey").is_err());
    }
}

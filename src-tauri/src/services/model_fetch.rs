//! 模型列表获取服务
//!
//! 通过 OpenAI 兼容的 GET /v1/models 端点获取供应商可用模型列表。
//! 主要面向第三方聚合站（硅基流动、OpenRouter 等），以及把 Anthropic
//! 协议挂在兼容子路径上的官方供应商（DeepSeek、Kimi、智谱 GLM 等）。

use reqwest::header::{HeaderValue, USER_AGENT};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::error::CommandError;

/// 获取到的模型信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchedModel {
    pub id: String,
    pub owned_by: Option<String>,
}

/// OpenAI 兼容的 /v1/models 响应格式
#[derive(Debug, Deserialize)]
struct ModelsResponse {
    data: Option<Vec<ModelEntry>>,
}

#[derive(Debug, Deserialize)]
struct ModelEntry {
    id: String,
    owned_by: Option<String>,
}

const FETCH_TIMEOUT_SECS: u64 = 15;

/// 404/405 响应体截断长度：避免把几十 KB HTML 404 页整页保留到错误串里。
const ERROR_BODY_MAX_CHARS: usize = 512;

/// Request endpoints a full URL can end with; the model list sits next to them
/// (`.../v4/chat/completions` → `.../v4/models`).
const FULL_URL_ENDPOINT_SUFFIXES: &[&str] = &["/chat/completions", "/responses", "/messages"];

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

/// Why a model list could not be fetched (CCS-239). It reaches the frontend as
/// a [`CommandError`] whose `code` names the case (`unauthorized`, `timeout`,
/// ...) and whose `key` is the i18n message, so the toast never depends on
/// the error text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelFetchError {
    /// No API key was given.
    MissingApiKey,
    /// The base URL is empty, or no models endpoint can be derived from it.
    InvalidUrl { detail: String },
    /// The endpoint answered 401 or 403.
    Unauthorized { status: u16, detail: String },
    /// Every candidate endpoint answered 404 or 405.
    NotFound { status: u16, detail: String },
    /// The request timed out.
    Timeout { detail: String },
    /// The request got no HTTP answer (DNS, connect, TLS, proxy...).
    Network { detail: String },
    /// A 2xx answer whose body is not a model list.
    Parse { detail: String },
    /// Any other non-success status.
    Http { status: u16, detail: String },
}

impl ModelFetchError {
    /// Classify a failed `send()`.
    pub(crate) fn from_send_error(err: &reqwest::Error) -> Self {
        let detail = describe_request_error(err);
        if err.is_timeout() {
            Self::Timeout { detail }
        } else {
            Self::Network { detail }
        }
    }

    /// Classify a success response whose body is not the expected JSON.
    pub(crate) fn from_body_error(err: &reqwest::Error) -> Self {
        Self::Parse {
            detail: describe_request_error(err),
        }
    }

    /// Classify a non-success status; `body` is truncated here.
    pub(crate) fn from_status(status: StatusCode, body: String) -> Self {
        let status_code = status.as_u16();
        let detail = format!("HTTP {status}: {}", truncate_body(body));
        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Self::Unauthorized {
                status: status_code,
                detail,
            },
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Self::NotFound {
                status: status_code,
                detail,
            },
            _ => Self::Http {
                status: status_code,
                detail,
            },
        }
    }

    /// Stable code the frontend switches on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingApiKey => "missing_api_key",
            Self::InvalidUrl { .. } => "invalid_url",
            Self::Unauthorized { .. } => "unauthorized",
            Self::NotFound { .. } => "not_found",
            Self::Timeout { .. } => "timeout",
            Self::Network { .. } => "network",
            Self::Parse { .. } => "parse",
            Self::Http { .. } => "http_status",
        }
    }

    /// i18n key of the message; `None` for statuses with no message of their own.
    fn key(&self) -> Option<&'static str> {
        Some(match self {
            Self::MissingApiKey => "providerForm.fetchModelsNeedApiKey",
            Self::InvalidUrl { .. } | Self::NotFound { .. } => {
                "providerForm.fetchModelsEndpointNotFound"
            }
            Self::Unauthorized { .. } => "providerForm.fetchModelsAuthFailed",
            Self::Timeout { .. } => "providerForm.fetchModelsTimeout",
            Self::Network { .. } => "providerForm.fetchModelsNetworkError",
            Self::Parse { .. } => "providerForm.fetchModelsInvalidResponse",
            Self::Http { .. } => return None,
        })
    }

    fn status(&self) -> Option<u16> {
        match self {
            Self::Unauthorized { status, .. }
            | Self::NotFound { status, .. }
            | Self::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    fn detail(&self) -> Option<&str> {
        match self {
            Self::MissingApiKey => None,
            Self::InvalidUrl { detail }
            | Self::Unauthorized { detail, .. }
            | Self::NotFound { detail, .. }
            | Self::Timeout { detail }
            | Self::Network { detail }
            | Self::Parse { detail }
            | Self::Http { detail, .. } => Some(detail),
        }
    }

    /// The message in Simplified Chinese and in English.
    fn texts(&self) -> (String, String) {
        match self {
            Self::MissingApiKey => (
                "获取模型列表需要 API Key".to_string(),
                "API Key is required to fetch models".to_string(),
            ),
            Self::InvalidUrl { detail } => (
                format!("无法确定模型列表端点: {detail}"),
                format!("Cannot derive the models endpoint: {detail}"),
            ),
            Self::Unauthorized { detail, .. } => (
                format!("鉴权失败: {detail}"),
                format!("Authentication failed: {detail}"),
            ),
            Self::NotFound { detail, .. } => (
                format!("所有候选端点均失败: {detail}"),
                format!("All candidates failed: {detail}"),
            ),
            Self::Timeout { detail } => (
                format!("请求超时: {detail}"),
                format!("Request timed out: {detail}"),
            ),
            Self::Network { detail } => (
                format!("请求失败: {detail}"),
                format!("Request failed: {detail}"),
            ),
            Self::Parse { detail } => (
                format!("无法解析模型列表响应: {detail}"),
                format!("Failed to parse response: {detail}"),
            ),
            Self::Http { detail, .. } => (detail.clone(), detail.clone()),
        }
    }

    /// Render for `language`, with `status` and `detail` as params.
    pub fn into_command_error(self, language: &str) -> CommandError {
        let (zh, en) = self.texts();
        let mut err = CommandError::new(
            self.code(),
            crate::settings::localized_text(language, &zh, &en),
        );
        err.key = self.key();
        if let Some(status) = self.status() {
            err = err.with_param("status", status);
        }
        if let Some(detail) = self.detail() {
            err = err.with_param("detail", detail);
        }
        err
    }
}

impl std::fmt::Display for ModelFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texts().1)
    }
}

impl std::error::Error for ModelFetchError {}

impl From<ModelFetchError> for CommandError {
    fn from(err: ModelFetchError) -> Self {
        err.into_command_error(&crate::settings::resolve_locale())
    }
}

/// reqwest 0.12's `Display` leaves out the cause ("error sending request for
/// url (...)"), so append the source chain ("Connection refused", ...).
fn describe_request_error(err: &reqwest::Error) -> String {
    let mut text = err.to_string();
    let mut source = std::error::Error::source(err);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// 获取供应商的可用模型列表
///
/// 使用 OpenAI 兼容的 GET /v1/models 端点，按候选列表顺序尝试。
pub async fn fetch_models(
    base_url: &str,
    api_key: &str,
    is_full_url: bool,
    models_url_override: Option<&str>,
    user_agent: Option<HeaderValue>,
) -> Result<Vec<FetchedModel>, ModelFetchError> {
    if api_key.is_empty() {
        return Err(ModelFetchError::MissingApiKey);
    }

    let candidates = build_models_url_candidates(base_url, is_full_url, models_url_override)
        .map_err(|detail| ModelFetchError::InvalidUrl { detail })?;
    let client = crate::proxy::http_client::get();
    let mut last_err: Option<ModelFetchError> = None;

    for url in &candidates {
        log::debug!("[ModelFetch] Trying endpoint: {url}");
        let mut request = client
            .get(url)
            .header("Authorization", format!("Bearer {api_key}"))
            .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS));
        // 自定义 User-Agent：部分 /models 端点同样有 UA 白名单（如 Kimi Coding Plan），
        // 与转发 / 检测路径共用同一 UA，避免"代理可用但取模型失败"。
        if let Some(ua) = &user_agent {
            request = request.header(USER_AGENT, ua.clone());
        }
        let response = request
            .send()
            .await
            .map_err(|e| ModelFetchError::from_send_error(&e))?;

        let status = response.status();

        if status.is_success() {
            let resp: ModelsResponse = response
                .json()
                .await
                .map_err(|e| ModelFetchError::from_body_error(&e))?;

            let mut models: Vec<FetchedModel> = resp
                .data
                .unwrap_or_default()
                .into_iter()
                .map(|m| FetchedModel {
                    id: m.id,
                    owned_by: m.owned_by,
                })
                .collect();

            models.sort_by(|a, b| a.id.cmp(&b.id));
            return Ok(models);
        }

        let err = ModelFetchError::from_status(status, response.text().await.unwrap_or_default());
        if matches!(err, ModelFetchError::NotFound { .. }) {
            last_err = Some(err);
            continue;
        }
        return Err(err);
    }

    Err(last_err.unwrap_or_else(|| ModelFetchError::InvalidUrl {
        detail: "no candidates".to_string(),
    }))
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
/// Full-URL mode strips [`FULL_URL_ENDPOINT_SUFFIXES`] and tries `{base}/models`
/// first, then `{root}/v1/models`.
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
        // The model list sits next to the request endpoint the full URL names:
        // .../api/paas/v4/chat/completions → .../api/paas/v4/models (CCS-239).
        if let Some(base) = FULL_URL_ENDPOINT_SUFFIXES
            .iter()
            .find_map(|suffix| trimmed.strip_suffix(suffix))
            .filter(|base| has_host(base))
        {
            candidates.push(format!("{base}/models"));
        }
        if let Some(idx) = trimmed.find("/v1/") {
            candidates.push(format!("{}/v1/models", &trimmed[..idx]));
        } else if let Some(idx) = trimmed.rfind('/') {
            let root = &trimmed[..idx];
            if has_host(root) {
                candidates.push(format!("{root}/v1/models"));
            }
        }
        if candidates.is_empty() {
            return Err("Cannot derive models endpoint from full URL".to_string());
        }
        return Ok(dedup_candidates(candidates));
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

    Ok(dedup_candidates(candidates))
}

/// 去重并保持首次出现顺序。候选最多 3 条，线性去重即可，不值得上 HashSet。
fn dedup_candidates(candidates: Vec<String>) -> Vec<String> {
    let mut unique: Vec<String> = Vec::with_capacity(candidates.len());
    for url in candidates {
        if !unique.iter().any(|u| u == &url) {
            unique.push(url);
        }
    }
    unique
}

/// `url` has something after `scheme://`.
fn has_host(url: &str) -> bool {
    url.find("://").is_some_and(|idx| url.len() > idx + 3)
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
    fn full_url_candidates_try_the_models_endpoint_next_to_the_request_path() {
        let c =
            build_models_url_candidates("https://host/api/paas/v4/chat/completions", true, None)
                .unwrap();
        assert_eq!(c[0], "https://host/api/paas/v4/models");

        for full_url in [
            "https://api.example.com/v1/responses",
            "https://api.example.com/v1/messages",
        ] {
            assert_eq!(
                build_models_url_candidates(full_url, true, None).unwrap(),
                vec!["https://api.example.com/v1/models"],
                "{full_url}"
            );
        }
    }

    use crate::test_support::loopback::{
        ensure_no_proxy_for_loopback, http_response, refused_base_url, spawn_once_server,
    };

    /// Fetch from one loopback endpoint that answers `response`.
    async fn fetch_error_from(response: String) -> ModelFetchError {
        let (base_url, handle) = spawn_once_server(Some(response));
        let models_url = format!("{base_url}/v1/models");
        let err = fetch_models(&base_url, "sk-test", false, Some(&models_url), None)
            .await
            .expect_err("the fetch fails");
        handle.join().unwrap();
        err
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn fetch_models_names_each_failure_by_code() {
        let _no_proxy = ensure_no_proxy_for_loopback();

        let unauthorized = fetch_error_from(http_response("401 Unauthorized", "{}")).await;
        assert_eq!(unauthorized.code(), "unauthorized");
        let unauthorized = unauthorized.into_command_error("en");
        assert_eq!(unauthorized.code, "unauthorized");
        assert_eq!(unauthorized.key, Some("providerForm.fetchModelsAuthFailed"));
        assert_eq!(unauthorized.params["status"], 401);

        let not_found = fetch_error_from(http_response("404 Not Found", "nope")).await;
        assert_eq!(not_found.code(), "not_found");
        let not_json = fetch_error_from(http_response("200 OK", "not-json")).await;
        assert_eq!(not_json.code(), "parse");

        let server_error =
            fetch_error_from(http_response("500 Internal Server Error", "boom")).await;
        let server_error = server_error.into_command_error("en");
        assert_eq!(server_error.code, "http_status");
        assert_eq!(server_error.key, None);
        assert_eq!(server_error.params["status"], 500);

        let refused = fetch_models(&refused_base_url(), "sk-test", false, None, None)
            .await
            .expect_err("a refused connection fails");
        assert_eq!(refused.code(), "network");
        // reqwest's own text leaves the cause out; the detail keeps it.
        assert!(
            refused.to_string().to_lowercase().contains("refused"),
            "{refused}"
        );
        assert_eq!(
            refused.into_command_error("en").key,
            Some("providerForm.fetchModelsNetworkError")
        );

        let missing_key = fetch_models("https://api.example.com", "", false, None, None)
            .await
            .expect_err("no API key");
        assert_eq!(missing_key.code(), "missing_api_key");
        let no_url = fetch_models("  ", "sk-test", false, None, None)
            .await
            .expect_err("no base URL");
        assert_eq!(no_url.code(), "invalid_url");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn a_request_that_times_out_is_a_timeout() {
        let _no_proxy = ensure_no_proxy_for_loopback();
        // Connections complete in the backlog but no response ever comes.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let send_error = crate::proxy::http_client::get()
            .get(format!("http://{}/", listener.local_addr().expect("addr")))
            .timeout(Duration::from_millis(200))
            .send()
            .await
            .expect_err("no answer");

        let err = ModelFetchError::from_send_error(&send_error);
        assert_eq!(err.code(), "timeout");
        assert_eq!(
            err.into_command_error("en").key,
            Some("providerForm.fetchModelsTimeout")
        );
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
}

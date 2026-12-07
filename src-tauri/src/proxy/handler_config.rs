//! Handler 配置模块
//!
//! 定义各 API 处理器的配置结构和使用量解析器

use crate::app_config::AppType;
use crate::proxy::response_processor::UsageRetention;
use crate::proxy::usage::parser::{codex_terminal_event_type, TokenUsage};
use serde_json::Value;

/// 使用量解析器类型别名
pub type StreamUsageParser = fn(&[Value]) -> Option<TokenUsage>;
pub type ResponseUsageParser = fn(&Value) -> Option<TokenUsage>;

/// 模型提取器类型别名
/// 参数: (流式事件列表, 请求中的模型名称) -> 最终使用的模型名称
pub type StreamModelExtractor = fn(&[Value], &str) -> String;

/// 流式 usage 事件预过滤器类型别名。
///
/// 参数是 SSE `data:` 原始字符串。返回 false 时跳过 JSON parse，避免在
/// token/chunk 高频路径上解析与 usage 无关的事件。
pub type StreamUsageEventFilter = fn(&str) -> bool;

/// 各 API 的使用量解析配置
#[derive(Clone, Copy)]
pub struct UsageParserConfig {
    /// 流式响应解析器
    pub stream_parser: StreamUsageParser,
    /// 非流式响应解析器
    pub response_parser: ResponseUsageParser,
    /// 流式响应中的模型提取器
    pub model_extractor: StreamModelExtractor,
    /// 流式 usage 事件预过滤器
    pub stream_event_filter: Option<StreamUsageEventFilter>,
    /// 流式解析器需要保留的 usage 事件
    pub usage_retention: UsageRetention,
    /// 应用类型字符串（用于日志记录）
    pub app_type_str: &'static str,
}

// ============================================================================
// 流式 usage 事件预过滤
// ============================================================================

/// 原始 JSON 文本里是否有某个键 `"field"` 的值不是 `null`（任意嵌套层级）。
///
/// 只做词法扫描、不解析 JSON：OpenAI 兼容流在每个 chunk 都带 `"usage":null`，
/// 单纯按键名匹配会让每个 chunk 都被完整解析。字符串里的转义引号（`\"usage\"`）
/// 和以该名字为前缀/后缀的键（`usageMetadata`、`prompt_usage`）都不算命中。
pub(crate) fn has_non_null_json_field(data: &str, field: &str) -> bool {
    let bytes = data.as_bytes();
    let mut search_from = 0;
    while let Some(offset) = data[search_from..].find(field) {
        let start = search_from + offset;
        let end = start + field.len();
        search_from = start + 1;
        if start == 0 || bytes[start - 1] != b'"' || bytes.get(end) != Some(&b'"') {
            continue;
        }
        let Some(value) = data[end + 1..]
            .trim_start_matches(|c: char| c.is_ascii_whitespace())
            .strip_prefix(':')
        else {
            continue;
        };
        let value = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if !value.is_empty() && !value.starts_with("null") {
            return true;
        }
    }
    false
}

pub fn claude_stream_usage_event_filter(data: &str) -> bool {
    data.contains("\"message_start\"") || data.contains("\"message_delta\"")
}

fn openai_stream_usage_event_filter(data: &str) -> bool {
    has_non_null_json_field(data, "usage")
}

pub fn codex_stream_usage_event_filter(data: &str) -> bool {
    data.contains("\"response.completed\"")
        || data.contains("\"response.incomplete\"")
        || data.contains("\"response.failed\"")
        || has_non_null_json_field(data, "usage")
}

fn gemini_stream_usage_event_filter(data: &str) -> bool {
    has_non_null_json_field(data, "usageMetadata")
}

// ============================================================================
// 模型提取器实现
// ============================================================================

/// Claude 流式响应模型提取（优先使用 usage.model）
///
/// 空字符串模型名视为缺失（转换层对无回显上游会合成 model:""），
/// 落到 fallback_model（映射后的出站模型或客户端请求模型）。
fn claude_model_extractor(events: &[Value], fallback_model: &str) -> String {
    // 首先尝试从解析的 usage 中获取模型
    if let Some(usage) = TokenUsage::from_claude_stream_events(events) {
        if let Some(model) = usage.model.filter(|m| !m.is_empty()) {
            return model;
        }
    }
    fallback_model.to_string()
}

/// OpenAI Chat Completions 流式响应模型提取（优先使用 usage.model）
fn openai_model_extractor(events: &[Value], fallback_model: &str) -> String {
    // 首先尝试从解析的 usage 中获取模型
    if let Some(usage) = TokenUsage::from_openai_stream_events(events) {
        if let Some(model) = usage.model.filter(|m| !m.is_empty()) {
            return model;
        }
    }
    // 回退：从事件中直接提取
    events
        .iter()
        .find_map(|e| e.get("model")?.as_str().filter(|m| !m.is_empty()))
        .unwrap_or(fallback_model)
        .to_string()
}

/// Codex 智能流式响应模型提取（自动检测格式）
fn codex_auto_model_extractor(events: &[Value], fallback_model: &str) -> String {
    // 首先尝试从解析的 usage 中获取模型
    if let Some(usage) = TokenUsage::from_codex_stream_events_auto(events) {
        if let Some(model) = usage.model.filter(|m| !m.is_empty()) {
            return model;
        }
    }
    // 回退：从 Responses 终止事件（completed / incomplete / failed）中提取
    events
        .iter()
        .find_map(|e| {
            codex_terminal_event_type(e)?;
            e.get("response")?
                .get("model")?
                .as_str()
                .filter(|m| !m.is_empty())
        })
        .or_else(|| {
            // 再回退：从 OpenAI 格式事件中提取
            events
                .iter()
                .find_map(|e| e.get("model")?.as_str().filter(|m| !m.is_empty()))
        })
        .unwrap_or(fallback_model)
        .to_string()
}

/// Gemini 流式响应模型提取（优先使用 usage.model）
fn gemini_model_extractor(events: &[Value], fallback_model: &str) -> String {
    // 首先尝试从解析的 usage 中获取模型
    if let Some(usage) = TokenUsage::from_gemini_stream_chunks(events) {
        if let Some(model) = usage.model.filter(|m| !m.is_empty()) {
            return model;
        }
    }
    fallback_model.to_string()
}

// ============================================================================
// 预定义配置
// ============================================================================

/// Claude API 解析配置
pub const CLAUDE_PARSER_CONFIG: UsageParserConfig = UsageParserConfig {
    stream_parser: TokenUsage::from_claude_stream_events,
    response_parser: TokenUsage::from_claude_response,
    model_extractor: claude_model_extractor,
    stream_event_filter: Some(claude_stream_usage_event_filter),
    usage_retention: UsageRetention::All,
    app_type_str: "claude",
};

/// OpenAI Chat Completions API 解析配置（用于 Codex /v1/chat/completions）
pub const OPENAI_PARSER_CONFIG: UsageParserConfig = UsageParserConfig {
    stream_parser: TokenUsage::from_openai_stream_events,
    response_parser: TokenUsage::from_openai_response,
    model_extractor: openai_model_extractor,
    stream_event_filter: Some(openai_stream_usage_event_filter),
    usage_retention: UsageRetention::FirstAndLast,
    app_type_str: "codex",
};

/// Codex 智能解析配置（自动检测 OpenAI 或 Codex 格式）
pub const CODEX_PARSER_CONFIG: UsageParserConfig = UsageParserConfig {
    stream_parser: TokenUsage::from_codex_stream_events_auto,
    response_parser: TokenUsage::from_codex_response_auto,
    model_extractor: codex_auto_model_extractor,
    stream_event_filter: Some(codex_stream_usage_event_filter),
    usage_retention: UsageRetention::FirstAndLast,
    app_type_str: "codex",
};

/// Gemini API 解析配置
pub const GEMINI_PARSER_CONFIG: UsageParserConfig = UsageParserConfig {
    stream_parser: TokenUsage::from_gemini_stream_chunks,
    response_parser: TokenUsage::from_gemini_response,
    model_extractor: gemini_model_extractor,
    stream_event_filter: Some(gemini_stream_usage_event_filter),
    usage_retention: UsageRetention::FirstAndLast,
    app_type_str: "gemini",
};

// ============================================================================
// Handler 配置（预留，用于进一步简化）
// ============================================================================

/// Handler 基础配置
///
/// 预留结构，可用于进一步统一各 handler 的配置
#[allow(dead_code)]
#[derive(Clone)]
pub struct HandlerConfig {
    /// 应用类型
    pub app_type: AppType,
    /// 日志标签
    pub tag: &'static str,
    /// 应用类型字符串
    pub app_type_str: &'static str,
    /// 使用量解析配置
    pub parser_config: &'static UsageParserConfig,
}

/// Claude Handler 配置
#[allow(dead_code)]
pub const CLAUDE_HANDLER_CONFIG: HandlerConfig = HandlerConfig {
    app_type: AppType::Claude,
    tag: "Claude",
    app_type_str: "claude",
    parser_config: &CLAUDE_PARSER_CONFIG,
};

/// Codex Chat Completions Handler 配置
#[allow(dead_code)]
pub const CODEX_CHAT_HANDLER_CONFIG: HandlerConfig = HandlerConfig {
    app_type: AppType::Codex,
    tag: "Codex",
    app_type_str: "codex",
    parser_config: &OPENAI_PARSER_CONFIG,
};

/// Codex Responses Handler 配置
#[allow(dead_code)]
pub const CODEX_RESPONSES_HANDLER_CONFIG: HandlerConfig = HandlerConfig {
    app_type: AppType::Codex,
    tag: "Codex",
    app_type_str: "codex",
    parser_config: &CODEX_PARSER_CONFIG,
};

/// Gemini Handler 配置
#[allow(dead_code)]
pub const GEMINI_HANDLER_CONFIG: HandlerConfig = HandlerConfig {
    app_type: AppType::Gemini,
    tag: "Gemini",
    app_type_str: "gemini",
    parser_config: &GEMINI_PARSER_CONFIG,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn has_non_null_json_field_rejects_null_values_with_any_whitespace() {
        for data in [
            r#"{"usage":null}"#,
            r#"{"usage" : null}"#,
            "{\"usage\"\t:\n null}",
            r#"{"choices":[],"usage":   null}"#,
        ] {
            assert!(!has_non_null_json_field(data, "usage"), "{data}");
        }
    }

    #[test]
    fn has_non_null_json_field_accepts_values_with_any_whitespace() {
        for data in [
            r#"{"usage":{"prompt_tokens":1}}"#,
            r#"{"usage" : {"prompt_tokens":1}}"#,
            "{\"usage\"\r\n:\t{}}",
            r#"{"usage":0}"#,
        ] {
            assert!(has_non_null_json_field(data, "usage"), "{data}");
        }
    }

    #[test]
    fn has_non_null_json_field_checks_every_occurrence_at_any_depth() {
        // Responses 事件里 usage 嵌在 response 对象中
        assert!(has_non_null_json_field(
            r#"{"type":"response.completed","response":{"usage":{"input_tokens":1}}}"#,
            "usage"
        ));
        assert!(!has_non_null_json_field(
            r#"{"type":"response.created","response":{"usage":null}}"#,
            "usage"
        ));
        // 前一个 null 不影响后面的非 null 值
        assert!(has_non_null_json_field(
            r#"{"a":{"usage":null},"usage":{"total_tokens":3}}"#,
            "usage"
        ));
    }

    #[test]
    fn has_non_null_json_field_ignores_other_keys_and_string_contents() {
        for data in [
            r#"{"usageMetadata":{"promptTokenCount":1}}"#,
            r#"{"prompt_usage":{"tokens":1}}"#,
            r#"{"text":"usage"}"#,
            r#"{"delta":{"content":"{\"usage\": {\"x\": 1}}"}}"#,
            r#"{"usage"}"#,
            r#"{"usage":"#,
            "usage",
        ] {
            assert!(!has_non_null_json_field(data, "usage"), "{data}");
        }
        assert!(has_non_null_json_field(
            r#"{"usageMetadata":{"promptTokenCount":1}}"#,
            "usageMetadata"
        ));
    }

    #[test]
    fn openai_stream_usage_event_filter_skips_null_usage_chunks() {
        assert!(!openai_stream_usage_event_filter(
            r#"{"id":"c1","choices":[{"index":0,"delta":{"content":"Hi"}}],"usage":null}"#
        ));
        assert!(!openai_stream_usage_event_filter(
            r#"{"id":"c1","choices":[{"index":0,"delta":{"content":"Hi"}}]}"#
        ));
        assert!(openai_stream_usage_event_filter(
            r#"{"id":"c1","choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2}}"#
        ));
    }

    #[test]
    fn gemini_stream_usage_event_filter_requires_usage_metadata() {
        assert!(gemini_stream_usage_event_filter(
            r#"{"candidates":[],"usageMetadata":{"promptTokenCount":3,"totalTokenCount":5}}"#
        ));
        assert!(!gemini_stream_usage_event_filter(
            r#"{"candidates":[],"usageMetadata":null}"#
        ));
        assert!(!gemini_stream_usage_event_filter(
            r#"{"candidates":[{"content":{"parts":[{"text":"hi"}]}}]}"#
        ));
    }

    #[test]
    fn codex_stream_usage_event_filter_accepts_terminal_events() {
        let incomplete = r#"{"type":"response.incomplete","response":{"model":"gpt-5","usage":{"input_tokens":100,"output_tokens":50}}}"#;
        let failed = r#"{"type":"response.failed","response":{"model":"gpt-5","usage":{"input_tokens":100,"output_tokens":50}}}"#;
        assert!(codex_stream_usage_event_filter(incomplete));
        assert!(codex_stream_usage_event_filter(failed));

        // Terminal events are kept even when the line carries no usage key.
        assert!(codex_stream_usage_event_filter(
            r#"{"type":"response.incomplete","response":{"model":"gpt-5"}}"#
        ));
        assert!(codex_stream_usage_event_filter(
            r#"{"type":"response.failed","response":{"model":"gpt-5"}}"#
        ));
        assert!(!codex_stream_usage_event_filter(
            r#"{"type":"response.output_text.delta","delta":"hi"}"#
        ));
        // response.created / in_progress 的 `"usage":null` 不再触发解析
        assert!(!codex_stream_usage_event_filter(
            r#"{"type":"response.created","response":{"id":"resp_1","usage":null}}"#
        ));
    }

    #[test]
    fn codex_auto_model_extractor_reads_model_from_incomplete_event() {
        let events = vec![
            json!({
                "type": "response.created",
                "response": {"id": "resp_123", "usage": null}
            }),
            json!({
                "type": "response.incomplete",
                "response": {"model": "gpt-5", "usage": null}
            }),
        ];

        assert_eq!(
            codex_auto_model_extractor(&events, "fallback-model"),
            "gpt-5"
        );
    }
}

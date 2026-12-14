use serde_json::{json, Map, Value};

const THINK_OPEN_TAG: &str = "<think>";
const THINK_CLOSE_TAG: &str = "</think>";

/// 从 SSE chunk 的 error 字段提取可报告的错误消息。占位形状（空对象、空消息、
/// false、空字符串等，常见于 OpenAI 兼容网关每 chunk 附带的 error 字段）返回
/// None——不应据此判定整条流失败（否则会把成功流误杀成 422，C12/C2234 目标人群）。
pub(crate) fn error_event_message(error: &Value) -> Option<String> {
    if let Some(msg) = error.get("message").and_then(|m| m.as_str()) {
        return (!msg.is_empty()).then(|| msg.to_string());
    }
    if let Some(s) = error.as_str() {
        return (!s.is_empty()).then(|| s.to_string());
    }
    None
}

// 穷举上游可能的 reasoning 回传字段，优先级：reasoning_content > reasoning(字符串/对象) > reasoning_details。
// 不依赖 provider meta 的 outputFormat 声明，因此对各家 Chat 兼容接口都能兜底提取。
pub(crate) fn extract_reasoning_field_text(value: &Value) -> Option<String> {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(reasoning) = value.get("reasoning") {
        for key in ["content", "text", "summary"] {
            if let Some(text) = reasoning.get(key).and_then(|v| v.as_str()) {
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }

    if let Some(details) = value.get("reasoning_details") {
        if let Some(text) = extract_reasoning_details_text(details) {
            return Some(text);
        }
    }

    None
}

fn extract_reasoning_details_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => (!text.is_empty()).then(|| text.to_string()),
        Value::Array(parts) => {
            let text = parts
                .iter()
                .filter_map(extract_reasoning_detail_part_text)
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            (!text.is_empty()).then_some(text)
        }
        Value::Object(_) => extract_reasoning_detail_part_text(value),
        _ => None,
    }
}

fn extract_reasoning_detail_part_text(value: &Value) -> Option<String> {
    for key in ["text", "content", "summary"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(parts) = value.get("parts").and_then(|v| v.as_array()) {
        let text = parts
            .iter()
            .filter_map(extract_reasoning_detail_part_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        return (!text.is_empty()).then_some(text);
    }

    None
}

pub(crate) fn extract_reasoning_summary_text(value: &Value) -> Option<String> {
    for key in ["reasoning_content", "content", "text"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    let summary = value.get("summary")?;
    if let Some(text) = summary.as_str() {
        return (!text.is_empty()).then(|| text.to_string());
    }

    let parts = summary.as_array()?;
    let text = parts
        .iter()
        .filter_map(|part| {
            part.get("text")
                .and_then(|v| v.as_str())
                .or_else(|| part.get("content").and_then(|v| v.as_str()))
                .or_else(|| part.as_str())
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");

    (!text.is_empty()).then_some(text)
}

pub(crate) fn append_reasoning_content(message: &mut Map<String, Value>, reasoning: &str) -> bool {
    let reasoning = reasoning.trim();
    if reasoning.is_empty() {
        return false;
    }

    match message.get_mut("reasoning_content") {
        Some(Value::String(existing)) if !existing.is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(reasoning);
        }
        _ => {
            message.insert(
                "reasoning_content".to_string(),
                Value::String(reasoning.to_string()),
            );
        }
    }
    true
}

pub(crate) fn attach_reasoning_content_field(item: &mut Value, reasoning: &str) -> bool {
    let reasoning = reasoning.trim();
    if reasoning.is_empty() {
        return false;
    }

    if let Some(obj) = item.as_object_mut() {
        obj.insert(
            "reasoning_content".to_string(),
            Value::String(reasoning.to_string()),
        );
        return true;
    }

    false
}

pub(crate) fn attach_optional_reasoning_content_field(
    item: &mut Value,
    reasoning: Option<&str>,
) -> bool {
    let Some(reasoning) = reasoning else {
        return false;
    };
    attach_reasoning_content_field(item, reasoning)
}

pub(crate) fn response_function_call_item(
    item_id: &str,
    status: &str,
    call_id: &str,
    name: &str,
    arguments: &str,
    reasoning: Option<&str>,
) -> Value {
    let mut item = json!({
        "id": item_id,
        "type": "function_call",
        "status": status,
        "call_id": call_id,
        "name": name,
        "arguments": arguments
    });
    attach_optional_reasoning_content_field(&mut item, reasoning);
    item
}

pub(crate) fn response_function_call_item_with_namespace(
    item_id: &str,
    status: &str,
    call_id: &str,
    name: &str,
    namespace: Option<&str>,
    arguments: &str,
    reasoning: Option<&str>,
) -> Value {
    let mut item =
        response_function_call_item(item_id, status, call_id, name, arguments, reasoning);
    if let Some(namespace) = namespace.filter(|value| !value.is_empty()) {
        if let Some(obj) = item.as_object_mut() {
            obj.insert("namespace".to_string(), json!(namespace));
        }
    }
    item
}

pub(crate) fn response_item_call_id(item: &Value) -> Option<String> {
    item.get("call_id")
        .or_else(|| item.get("id"))
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

pub(crate) fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(value) => value.trim().is_empty(),
        Value::Array(value) => value.is_empty(),
        Value::Object(value) => value.is_empty(),
        _ => false,
    }
}

pub(crate) fn split_leading_think_block(text: &str) -> Option<(String, String)> {
    let leading_ws_len = text.len() - text.trim_start().len();
    let after_ws = &text[leading_ws_len..];
    if !after_ws.starts_with(THINK_OPEN_TAG) {
        return None;
    }

    let body_start = leading_ws_len + THINK_OPEN_TAG.len();
    let close_relative = text[body_start..].find(THINK_CLOSE_TAG)?;
    let close_start = body_start + close_relative;
    let answer_start = close_start + THINK_CLOSE_TAG.len();

    Some((
        text[body_start..close_start].trim().to_string(),
        strip_think_answer_separator(&text[answer_start..]).to_string(),
    ))
}

fn strip_think_answer_separator(text: &str) -> &str {
    text.trim_start_matches(['\r', '\n', '\t', ' '])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_field_precedence() {
        // reasoning_content wins over every other field.
        let value = json!({
            "reasoning_content": "rc",
            "reasoning": "r",
            "reasoning_details": [{"text": "d"}]
        });
        assert_eq!(extract_reasoning_field_text(&value).as_deref(), Some("rc"));
        // An empty reasoning_content falls through to a reasoning string.
        let value = json!({"reasoning_content": "", "reasoning": "r"});
        assert_eq!(extract_reasoning_field_text(&value).as_deref(), Some("r"));
        // A reasoning object is read by content, then text, then summary.
        let value = json!({"reasoning": {"text": "t", "summary": "s"}});
        assert_eq!(extract_reasoning_field_text(&value).as_deref(), Some("t"));
        let value = json!({"reasoning": {"content": "c", "text": "t"}});
        assert_eq!(extract_reasoning_field_text(&value).as_deref(), Some("c"));
        // reasoning_details parts (and nested parts) are joined.
        let value = json!({
            "reasoning": {},
            "reasoning_details": [{"text": "one"}, {"parts": [{"content": "two"}]}, {"text": ""}]
        });
        assert_eq!(
            extract_reasoning_field_text(&value).as_deref(),
            Some("one\n\ntwo")
        );
        assert_eq!(extract_reasoning_field_text(&json!({"content": "x"})), None);
        assert_eq!(
            extract_reasoning_field_text(&json!({"reasoning_details": "plain"})).as_deref(),
            Some("plain")
        );
    }

    #[test]
    fn reasoning_summary_prefers_content_fields_then_summary_parts() {
        assert_eq!(
            extract_reasoning_summary_text(&json!({"reasoning_content": "rc", "summary": "s"}))
                .as_deref(),
            Some("rc")
        );
        assert_eq!(
            extract_reasoning_summary_text(&json!({"summary": [{"text": "a"}, "b", {"x": 1}]}))
                .as_deref(),
            Some("a\n\nb")
        );
        assert_eq!(
            extract_reasoning_summary_text(&json!({"summary": []})),
            None
        );
    }

    #[test]
    fn think_block_split_edge_cases() {
        // Leading whitespace before <think> is allowed and dropped.
        assert_eq!(
            split_leading_think_block("\n  <think> plan </think>\n\nanswer"),
            Some(("plan".to_string(), "answer".to_string()))
        );
        // A missing close tag is not a complete think block.
        assert_eq!(split_leading_think_block("<think>still thinking"), None);
        // Text before the open tag means it is not a leading think block.
        assert_eq!(split_leading_think_block("hi <think>x</think>"), None);
        // An empty block and an empty answer are both fine.
        assert_eq!(
            split_leading_think_block("<think></think>"),
            Some((String::new(), String::new()))
        );
        // Only the first close tag ends the block.
        assert_eq!(
            split_leading_think_block("<think>a</think>b</think>"),
            Some(("a".to_string(), "b</think>".to_string()))
        );
    }

    #[test]
    fn reasoning_content_append_and_attach_ignore_blank_text() {
        let mut message = Map::new();
        assert!(!append_reasoning_content(&mut message, "  "));
        assert!(append_reasoning_content(&mut message, " first "));
        assert!(append_reasoning_content(&mut message, "second"));
        assert_eq!(message["reasoning_content"], "first\n\nsecond");

        let mut item = json!({"type": "function_call"});
        assert!(!attach_optional_reasoning_content_field(&mut item, None));
        assert!(!attach_reasoning_content_field(&mut item, "\n"));
        assert!(attach_reasoning_content_field(&mut item, " why "));
        assert_eq!(item["reasoning_content"], "why");
    }

    #[test]
    fn error_message_and_call_id_helpers() {
        assert_eq!(
            error_event_message(&json!({"message": "boom"})).as_deref(),
            Some("boom")
        );
        assert_eq!(error_event_message(&json!({"message": ""})), None);
        assert_eq!(error_event_message(&json!({})), None);
        assert_eq!(error_event_message(&json!("raw")).as_deref(), Some("raw"));
        assert_eq!(error_event_message(&json!(false)), None);

        assert_eq!(
            response_item_call_id(&json!({"call_id": " c1 ", "id": "i1"})).as_deref(),
            Some("c1")
        );
        assert_eq!(
            response_item_call_id(&json!({"id": "i1"})).as_deref(),
            Some("i1")
        );
        assert_eq!(response_item_call_id(&json!({"call_id": " "})), None);

        assert!(is_empty_value(&json!(null)));
        assert!(is_empty_value(&json!(" ")));
        assert!(is_empty_value(&json!({})));
        assert!(!is_empty_value(&json!(0)));
    }
}

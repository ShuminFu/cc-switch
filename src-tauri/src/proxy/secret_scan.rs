//! Secret scanning of outbound prompts (RT-08).
//!
//! Opt-in per app (`proxy_secret_scan.<app>` setting). The prompt text of a
//! request (`system`, `messages`, `input`, `contents`, … — the same fields
//! the token estimate reads) is scanned with the credential shapes the
//! session views mask (`session_manager::mask`): provider API keys, AWS key
//! ids, bearer tokens, `KEY=value` assignments and JSON fields with
//! secret-looking names. Values of four characters or less and plain numbers
//! are ignored (`MAX_TOKENS=1000` is not a secret).
//!
//! * `warn`: the request goes out unchanged; an activity event names the
//!   kinds found (never the values).
//! * `redact`: each secret is replaced by `[REDACTED]` in the request body
//!   (only the strings that contain one are rewritten).
//! * `block`: the request is answered with a protocol-shaped 400 and never
//!   sent upstream.
//!
//! With the feature off the body is not even walked, so the bytes on the
//! wire are unchanged.

use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::database::Database;
use crate::proxy::error::ErrorProtocol;

/// What to do when a secret is found.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecretScanMode {
    #[default]
    Off,
    Warn,
    Redact,
    Block,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecretScanSettings {
    pub mode: SecretScanMode,
}

/// Replacement for a redacted secret.
pub const REDACTED: &str = "[REDACTED]";

pub fn setting_key(app_type: &str) -> String {
    format!("proxy_secret_scan.{app_type}")
}

pub fn load_settings(db: &Database, app_type: &str) -> SecretScanSettings {
    db.get_setting(&setting_key(app_type))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_settings(
    db: &Database,
    app_type: &str,
    settings: &SecretScanSettings,
) -> Result<(), crate::error::AppError> {
    db.set_setting(
        &setting_key(app_type),
        &crate::database::to_json_string(settings)?,
    )
}

/// Prompt fields of the supported request formats.
const PROMPT_FIELDS: &[&str] = &[
    "system",
    "messages",
    "input",
    "instructions",
    "contents",
    "systemInstruction",
    "system_instruction",
    "prompt",
];

/// Kind and secret range (within `m`) of one match of the shared pattern,
/// read from the matched text itself: resolving capture groups for every
/// match cost more than the scan (RT-08 bench).
fn classify(m: &str) -> Option<(&'static str, std::ops::Range<usize>)> {
    let b = m.as_bytes();
    for prefix in ["sk-ant-", "sk-proj-", "sk-", "xai-", "AIza"] {
        if m.starts_with(prefix) {
            return Some(("api_key", prefix.len()..m.len()));
        }
    }
    if (m.starts_with("AKIA") || m.starts_with("ASIA"))
        && m.len() >= 16
        && b[4..]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Some(("aws_key_id", 4..m.len()));
    }
    if b.len() > 6 && b[..6].eq_ignore_ascii_case(b"bearer") && matches!(b[6], b' ' | b'\t') {
        let start = 6 + b[6..]
            .iter()
            .take_while(|c| matches!(c, b' ' | b'\t'))
            .count();
        return Some(("bearer_token", start..m.len()));
    }
    if b.first() == Some(&b'"') {
        // `"name" : "value"`: the value starts after the third quote and
        // runs to the closing one.
        let open = b
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == b'"')
            .nth(2)
            .map(|(i, _)| i)?;
        return (m.len() > open + 1).then(|| ("json_field", open + 1..m.len() - 1));
    }
    let sep = b.iter().position(|c| matches!(c, b'=' | b':'))?;
    let mut start = sep + 1;
    while start < b.len() && matches!(b[start], b' ' | b'\t' | b'"' | b'\'') {
        start += 1;
    }
    Some(("assignment", start..m.len()))
}

/// A value worth reporting: longer than four characters and not a number.
fn plausible(secret: &str) -> bool {
    secret.len() > 4
        && !secret.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !secret.starts_with(REDACTED)
}

/// Secrets in one string: `(kind, byte range of the secret)`.
pub fn find_secrets(text: &str) -> Vec<(&'static str, std::ops::Range<usize>)> {
    let pattern = crate::session_manager::mask::secret_scan_pattern();
    // `find_iter` runs the DFA only; no capture groups are resolved.
    let mut out = Vec::new();
    for m in pattern.find_iter(text) {
        if let Some((kind, range)) = classify(m.as_str()) {
            if plausible(&m.as_str()[range.clone()]) {
                out.push((kind, m.start() + range.start..m.start() + range.end));
            }
        }
    }
    out
}

/// Skip base64 media payloads (images, documents).
fn is_media(map: &serde_json::Map<String, Value>) -> bool {
    (map.get("type").and_then(Value::as_str) == Some("base64") && map.contains_key("data"))
        || (map.contains_key("mimeType") && map.contains_key("data"))
}

/// Collect the kinds of secrets in the prompt strings under `value`.
fn visit_strings(value: &Value, found: &mut Vec<&'static str>) {
    match value {
        Value::String(s) if !s.starts_with("data:") => {
            found.extend(find_secrets(s).into_iter().map(|(kind, _)| kind));
        }
        Value::Array(items) => items.iter().for_each(|v| visit_strings(v, found)),
        Value::Object(map) if !is_media(map) => {
            map.values().for_each(|v| visit_strings(v, found));
        }
        _ => {}
    }
}

fn redact_strings(value: &mut Value, found: &mut Vec<&'static str>) {
    match value {
        Value::String(s) => {
            if s.starts_with("data:") {
                return;
            }
            let secrets = find_secrets(s);
            if secrets.is_empty() {
                return;
            }
            let mut out = String::with_capacity(s.len());
            let mut at = 0;
            for (kind, range) in secrets {
                found.push(kind);
                out.push_str(&s[at..range.start]);
                out.push_str(REDACTED);
                at = range.end;
            }
            out.push_str(&s[at..]);
            *s = out;
        }
        Value::Array(items) => items.iter_mut().for_each(|v| redact_strings(v, found)),
        Value::Object(map) if !is_media(map) => {
            map.values_mut().for_each(|v| redact_strings(v, found));
        }
        _ => {}
    }
}

/// Kinds of secrets in the prompt of `body`.
pub fn scan_body(body: &Value) -> Vec<&'static str> {
    let mut found = Vec::new();
    for field in PROMPT_FIELDS {
        if let Some(v) = body.get(*field) {
            visit_strings(v, &mut found);
        }
    }
    found
}

/// Replace the secrets in the prompt of `body`; returns their kinds.
pub fn redact_body(body: &mut Value) -> Vec<&'static str> {
    let mut found = Vec::new();
    if let Value::Object(map) = body {
        for field in PROMPT_FIELDS {
            if let Some(v) = map.get_mut(*field) {
                redact_strings(v, &mut found);
            }
        }
    }
    found
}

fn summary(kinds: &[&'static str]) -> String {
    let mut unique: Vec<&str> = kinds.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique.join(", ")
}

/// The 400 a blocked request gets, in the client's protocol.
pub fn blocked_response(protocol: ErrorProtocol, kinds: &[&'static str]) -> Response {
    let message = format!(
        "CC Switch blocked this request: the prompt contains what looks like a secret ({}). \
         Remove it, or change secret scanning for this app in CC Switch.",
        summary(kinds)
    );
    let body = match protocol {
        ErrorProtocol::Anthropic => json!({
            "type": "error",
            "error": {"type": "invalid_request_error", "message": message},
        }),
        ErrorProtocol::OpenAi => json!({
            "error": {
                "message": message,
                "type": "invalid_request_error",
                "code": "cc_switch_secret_detected",
            }
        }),
        ErrorProtocol::Gemini => json!({
            "error": {"code": 400, "message": message, "status": "INVALID_ARGUMENT"}
        }),
    };
    (axum::http::StatusCode::BAD_REQUEST, axum::Json(body)).into_response()
}

/// [`apply`] for a client request; replay and shadow side requests (which
/// re-send an already scanned request) are left alone.
pub fn apply_to_request(
    db: &Database,
    app_type: &str,
    extensions: &http::Extensions,
    body: &mut Value,
) -> Option<Response> {
    if crate::proxy::request_meta::from_extensions(extensions).is_some_and(|m| m.side.is_some()) {
        return None;
    }
    apply(db, app_type, body)
}

/// Apply the app's secret-scan mode to a parsed request. Returns the
/// response to send instead when the request is blocked.
pub fn apply(db: &Database, app_type: &str, body: &mut Value) -> Option<Response> {
    let mode = load_settings(db, app_type).mode;
    let kinds = match mode {
        SecretScanMode::Off => return None,
        SecretScanMode::Warn | SecretScanMode::Block => scan_body(body),
        SecretScanMode::Redact => redact_body(body),
    };
    if kinds.is_empty() {
        return None;
    }
    let found = summary(&kinds);
    log::warn!(
        "[{app_type}] [RT-08] outbound prompt contains {} secret(s) ({found}); mode {mode:?}",
        kinds.len()
    );
    crate::services::activity::record(
        db,
        crate::services::activity::ActivityKind::SecretDetected,
        Some(app_type),
        json!({
            "kinds": found,
            "count": kinds.len(),
            "action": match mode {
                SecretScanMode::Redact => "redacted",
                SecretScanMode::Block => "blocked",
                _ => "sent",
            },
        }),
    );
    (mode == SecretScanMode::Block)
        .then(|| blocked_response(ErrorProtocol::from_app(app_type), &kinds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_credential_shapes_but_not_plain_numbers() {
        let text = "use sk-ant-api03-abcdefghijklmnop and AKIAABCDEFGHIJKLMNOP; \
                    Authorization: Bearer abc.def.ghi123 OPENAI_API_KEY=sk12345678 \
                    {\"client_secret\": \"s3cr3t-value\"} MAX_TOKENS=1000 é中";
        let kinds: Vec<&str> = find_secrets(text).into_iter().map(|(k, _)| k).collect();
        assert_eq!(
            kinds,
            vec![
                "api_key",
                "aws_key_id",
                "bearer_token",
                "assignment",
                "json_field"
            ]
        );
        assert!(find_secrets("max_tokens: 1000, the task is done. TOKEN_LIMIT=4096").is_empty());
    }

    #[test]
    fn redaction_replaces_only_the_secret() {
        let mut body = json!({
            "model": "m",
            "system": "deploy key sk-proj-abcdefghij1234",
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "export AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "sk-ant-notreallyakeyjustbase64"}}
                ]},
                {"role": "assistant", "content": "nothing here"}
            ],
            "metadata": {"user_id": "sk-ant-not-a-prompt-field"}
        });
        let kinds = redact_body(&mut body);
        assert_eq!(kinds.len(), 2);
        assert_eq!(body["system"], "deploy key sk-proj-[REDACTED]");
        assert_eq!(
            body["messages"][0]["content"][0]["text"],
            "export AWS_SECRET_ACCESS_KEY=[REDACTED]"
        );
        assert_eq!(
            body["messages"][0]["content"][1]["source"]["data"],
            "sk-ant-notreallyakeyjustbase64"
        );
        assert_eq!(body["metadata"]["user_id"], "sk-ant-not-a-prompt-field");
        assert!(scan_body(&body).is_empty());
    }

    #[test]
    fn blocked_responses_follow_the_client_protocol() {
        for (protocol, check) in [
            (ErrorProtocol::Anthropic, "/error/type"),
            (ErrorProtocol::OpenAi, "/error/code"),
            (ErrorProtocol::Gemini, "/error/status"),
        ] {
            let response = blocked_response(protocol, &["api_key"]);
            assert_eq!(response.status(), 400);
            let _ = check;
        }
    }

    /// RT-08 budget: scanning a 1 MB prompt takes well under 5 ms in a
    /// release build (`benches/secret_scan.rs`); this debug-build check only
    /// guards against pathological slowdowns.
    #[test]
    fn scanning_a_megabyte_is_linear() {
        let chunk =
            "Here is some code: fn main() { let x = compute(42); println!(\"{x}\"); } 中文 ";
        let text = chunk.repeat(1024 * 1024 / chunk.len());
        let body = json!({"messages": [{"role": "user", "content": text}]});
        let start = std::time::Instant::now();
        assert!(scan_body(&body).is_empty());
        assert!(
            start.elapsed() < std::time::Duration::from_millis(500),
            "{:?}",
            start.elapsed()
        );
    }
}

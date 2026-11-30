//! Working directory of the client CLI, read from a request body (UX-13).
//!
//! Coding CLIs put their working directory into the prompt they send:
//! Claude Code (`Working directory: /path` in the system prompt's `<env>`),
//! Codex (`<cwd>/path</cwd>` in the `<environment_context>` input item) and
//! Gemini CLI (`I'm currently working in the directory: /path`). The proxy
//! records it on the usage row so requests without a client session id can
//! still be attributed to a session by working directory + time window.
//! Only the prompt fields are inspected, with a character budget.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

/// Characters of prompt text inspected per request.
const BUDGET: usize = 256 * 1024;

fn patterns() -> &'static [Regex] {
    static P: OnceLock<Vec<Regex>> = OnceLock::new();
    P.get_or_init(|| {
        [
            r"(?m)^\s*Working directory:\s*(\S[^\r\n]*?)\s*$",
            r"<cwd>\s*([^<\r\n]+?)\s*</cwd>",
            r"(?m)I'm currently working in the directory:\s*(\S[^\r\n]*?)\s*$",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("valid cwd regex"))
        .collect()
    })
}

fn collect<'a>(v: &'a Value, depth: usize, out: &mut Vec<&'a str>, budget: &mut usize) {
    if *budget == 0 || depth > 5 {
        return;
    }
    match v {
        Value::String(s) => {
            *budget = budget.saturating_sub(s.len());
            out.push(s);
        }
        Value::Array(items) => {
            for item in items.iter().take(8) {
                collect(item, depth + 1, out, budget);
            }
        }
        Value::Object(map) => {
            for key in ["text", "content", "parts", "system", "instructions"] {
                if let Some(inner) = map.get(key) {
                    collect(inner, depth + 1, out, budget);
                }
            }
        }
        _ => {}
    }
}

/// The client's working directory, when the request carries one.
pub fn extract_client_cwd(body: &Value) -> Option<String> {
    let mut texts = Vec::new();
    let mut budget = BUDGET;
    for key in [
        "system",
        "instructions",
        "input",
        "messages",
        "contents",
        "systemInstruction",
    ] {
        if let Some(v) = body.get(key) {
            collect(v, 0, &mut texts, &mut budget);
        }
    }
    for text in texts {
        for re in patterns() {
            if let Some(m) = re.captures(text).and_then(|c| c.get(1)) {
                let raw = m.as_str().trim();
                let cwd = raw.trim_end_matches(['/', '\\']);
                // `/` stays `/`; other paths lose their trailing separator.
                let cwd = if cwd.is_empty() { raw } else { cwd };
                if !cwd.is_empty() {
                    return Some(cwd.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_claude_code_system_prompt() {
        let body = json!({
            "system": [
                {"type": "text", "text": "You are Claude Code."},
                {"type": "text", "text": "<env>\nWorking directory: /home/dev/app\nIs directory a git repo: Yes\n</env>"}
            ],
            "messages": [{"role": "user", "content": "hi"}]
        });
        assert_eq!(extract_client_cwd(&body).as_deref(), Some("/home/dev/app"));
    }

    #[test]
    fn reads_codex_environment_context() {
        let body = json!({
            "instructions": "You are Codex.",
            "input": [{
                "type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "<environment_context>\n  <cwd>/work/api/</cwd>\n</environment_context>"}]
            }]
        });
        assert_eq!(extract_client_cwd(&body).as_deref(), Some("/work/api"));
    }

    #[test]
    fn reads_gemini_cli_context_and_ignores_others() {
        let body = json!({"contents": [{"role": "user", "parts": [{"text": "My operating system is: linux\nI'm currently working in the directory: C:\\src\\tool\n"}]}]});
        assert_eq!(extract_client_cwd(&body).as_deref(), Some("C:\\src\\tool"));
        assert_eq!(
            extract_client_cwd(&json!({"messages": [{"role": "user", "content": "no cwd here"}]})),
            None
        );
    }
}

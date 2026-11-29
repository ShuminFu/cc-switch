//! Golden-fixture tests for the protocol bridges (INFRA-09).
//!
//! Each file in `tests/fixtures/bridges/<bridge>/<case>.json` holds
//! `{ "input": ..., "expected": ... }`. The test runs the named converter on
//! `input` and compares the result with `expected` after normalising random
//! identifiers. These are characterisation tests: they freeze today's
//! behaviour so the planned bridge refactor (REF-13) cannot change output
//! silently. Regenerate with `UPDATE_GOLDEN=1 cargo test golden`.

use serde_json::Value;
use std::path::PathBuf;

fn run_bridge(bridge: &str, input: Value) -> Result<Value, String> {
    use super::{
        transform, transform_codex_anthropic, transform_codex_chat, transform_gemini,
        transform_responses,
    };
    let r = match bridge {
        "anthropic_to_openai" => transform::anthropic_to_openai(input),
        "anthropic_to_responses" => {
            transform_responses::anthropic_to_responses(input, None, false, false)
        }
        "anthropic_to_gemini" => transform_gemini::anthropic_to_gemini(input),
        "responses_to_anthropic" => transform_responses::responses_to_anthropic(input),
        "gemini_to_anthropic" => transform_gemini::gemini_to_anthropic(input),
        "responses_to_chat_completions" => {
            transform_codex_chat::responses_to_chat_completions(input)
        }
        "chat_completion_to_response" => transform_codex_chat::chat_completion_to_response(input),
        "responses_request_to_anthropic" => {
            transform_codex_anthropic::responses_request_to_anthropic(input, 8192)
        }
        "anthropic_response_to_responses" => {
            transform_codex_anthropic::anthropic_response_to_responses(input)
        }
        other => return Err(format!("unknown bridge {other}")),
    };
    r.map_err(|e| e.to_string())
}

/// Replace values that are random per run (uuid-based ids, timestamps) with stable placeholders.
fn normalise(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                let volatile_key = matches!(k.as_str(), "created" | "created_at" | "createdAt");
                if volatile_key && (val.is_number() || val.is_string()) {
                    *val = Value::String("<ts>".into());
                    continue;
                }
                normalise(val);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalise),
        Value::String(s) => {
            // ids like "toolu_<32 hex>" / "call_<uuid>" are random per run: keep the prefix
            if let Some(pos) = s.rfind(|c: char| c == '_' || c == '-') {
                let tail = &s[pos + 1..];
                if tail.len() >= 20 && tail.chars().all(|c| c.is_ascii_hexdigit()) {
                    *s = format!("{}<id>", &s[..=pos]);
                }
            } else if s.len() >= 32 && s.chars().all(|c| c.is_ascii_hexdigit()) {
                *s = "<id>".to_string();
            }
        }
        _ => {}
    }
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bridges")
}

#[test]
fn golden_bridge_fixtures() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let mut failures = Vec::new();
    let mut count = 0;
    let mut bridges: Vec<_> = std::fs::read_dir(fixture_root())
        .expect("fixtures dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .collect();
    bridges.sort_by_key(|e| e.file_name());
    for bridge_dir in bridges {
        let bridge = bridge_dir.file_name().to_string_lossy().to_string();
        let mut files: Vec<_> = std::fs::read_dir(bridge_dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
            .collect();
        files.sort();
        for path in files {
            count += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            let mut fixture: Value = serde_json::from_str(&text).unwrap();
            let input = fixture["input"].clone();
            let mut actual = match run_bridge(&bridge, input) {
                Ok(v) => v,
                Err(e) => serde_json::json!({ "error": e }),
            };
            normalise(&mut actual);
            if update || fixture["expected"].is_null() {
                fixture["expected"] = actual;
                let mut out = serde_json::to_string_pretty(&fixture).unwrap();
                out.push('\n');
                std::fs::write(&path, out).unwrap();
                continue;
            }
            if fixture["expected"] != actual {
                failures.push(format!(
                    "{}\n  expected: {}\n  actual:   {}",
                    path.display(),
                    fixture["expected"],
                    actual
                ));
            }
        }
    }
    assert!(count > 0, "no golden fixtures found");
    assert!(
        failures.is_empty(),
        "{} golden fixture(s) changed (run with UPDATE_GOLDEN=1 if intended):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

//! Recorded-traffic differential corpus (REF-04).
//!
//! `src-tauri/tests/fixtures/bridge/recorded_corpus.jsonl` holds only payloads
//! that were recorded from a real provider or published verbatim by one (each
//! case names its `source`; see the README next to the file). Nothing in it is
//! generated. `expected` is the output of the pre-IR transforms at commit
//! 3d88e770^, recorded by running that tree on the same inputs.
//!
//! The tests check that every case is sourced and already free of secrets
//! (`bridge_capture` sanitizes it to itself), and that the current pipeline
//! reproduces the old output byte for byte (plus the in-tree legacy oracles,
//! where a kind has one).

use super::corpus::{current, legacy};
use crate::proxy::bridge_capture;
use serde_json::Value;
use std::io::Write as _;

const RECORDED_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/bridge/recorded_corpus.jsonl"
);

fn load() -> Vec<Value> {
    std::fs::read_to_string(RECORDED_PATH)
        .expect("read recorded corpus")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("corpus line is JSON"))
        .collect()
}

/// The bridges mint a random id for a Gemini function call that has none
/// (`gemini_synth_<32 hex>`). Number those ids by first appearance so both the
/// recording and the comparison are deterministic; the pre-IR recording used
/// the same rule.
fn normalize(value: &Value) -> String {
    let re = regex::Regex::new(r"gemini_synth_[0-9a-f]{32}").unwrap();
    let text = serde_json::to_string(value).unwrap();
    let mut seen: Vec<String> = Vec::new();
    re.replace_all(&text, |caps: &regex::Captures| {
        let id = caps[0].to_string();
        let n = seen.iter().position(|s| *s == id).unwrap_or_else(|| {
            seen.push(id);
            seen.len() - 1
        });
        format!("gemini_synth_{n:032}")
    })
    .into_owned()
}

fn save(cases: &[Value]) {
    let mut out = String::new();
    for case in cases {
        out.push_str(&serde_json::to_string(case).unwrap());
        out.push('\n');
    }
    let mut file = std::fs::File::create(RECORDED_PATH).expect("open recorded corpus");
    file.write_all(out.as_bytes())
        .expect("write recorded corpus");
}

#[test]
fn recorded_corpus_cases_are_sourced_and_free_of_secrets() {
    let cases = load();
    assert!(!cases.is_empty());
    let mut ids = std::collections::HashSet::new();
    for case in &cases {
        let id = case["id"].as_str().expect("id");
        assert!(ids.insert(id.to_string()), "duplicate id {id}");
        let source = case["source"].as_str().unwrap_or_default();
        assert!(
            source.starts_with("vendor-docs:https://")
                || source.starts_with("repo:")
                || source.starts_with("capture:")
                || source.starts_with("issue:"),
            "{id}: unsourced case ({source:?})"
        );
        assert!(
            !source.starts_with("generated"),
            "{id}: generated cases belong in generated_corpus.jsonl"
        );
        let kind = case["kind"].as_str().expect("kind");
        let input = &case["input"];
        assert_eq!(
            &bridge_capture::sanitize_input(kind, input.clone()),
            input,
            "{id}: input still carries something the capture sanitizer strips"
        );
        assert!(
            !case["expected"].is_null(),
            "{id} has no recorded output; see the README"
        );
    }
}

#[test]
fn recorded_corpus_matches_pre_ir_output() {
    let mut diffs = Vec::new();
    for case in load() {
        let (id, kind) = (case["id"].as_str().unwrap(), case["kind"].as_str().unwrap());
        let expected = normalize(&case["expected"]);
        let actual = normalize(&current(kind, &case["input"]));
        if actual != expected {
            diffs.push(format!(
                "{id} (current)\n  expected: {expected}\n  actual:   {actual}"
            ));
        }
        if let Some(oracle) = legacy(kind, &case["input"]) {
            let oracle = normalize(&oracle);
            if oracle != expected {
                diffs.push(format!(
                    "{id} (legacy oracle)\n  expected: {expected}\n  oracle:   {oracle}"
                ));
            }
        }
    }
    assert!(
        diffs.is_empty(),
        "{} recorded-corpus mismatches:\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}

/// Run every input through the capture sanitizer (for lines added by hand).
/// A case whose input changes loses its `expected`, which must be recorded
/// again.
#[test]
#[ignore = "rewrites the fixture; run with BRIDGE_CORPUS_SANITIZE=1"]
fn sanitize_recorded_corpus() {
    if std::env::var("BRIDGE_CORPUS_SANITIZE").as_deref() != Ok("1") {
        return;
    }
    let cases: Vec<Value> = load()
        .into_iter()
        .map(|mut case| {
            let kind = case["kind"].as_str().unwrap().to_string();
            let clean = bridge_capture::sanitize_input(&kind, case["input"].clone());
            if clean != case["input"] {
                case["input"] = clean;
                if let Some(map) = case.as_object_mut() {
                    map.remove("expected");
                }
            }
            case
        })
        .collect();
    save(&cases);
}

/// Fill in a missing `expected` from the code under test. Use it only on code
/// whose output you trust as the baseline (the committed cases were recorded
/// on the pre-IR tree, 3d88e770^; see the README).
#[test]
#[ignore = "writes the fixture; run with BRIDGE_CORPUS_RECORD=1"]
fn record_recorded_corpus() {
    if std::env::var("BRIDGE_CORPUS_RECORD").as_deref() != Ok("1") {
        return;
    }
    let cases: Vec<Value> = load()
        .into_iter()
        .map(|mut case| {
            if case["expected"].is_null() {
                let kind = case["kind"].as_str().unwrap().to_string();
                let first = normalize(&current(&kind, &case["input"]));
                let second = normalize(&current(&kind, &case["input"]));
                assert_eq!(first, second, "{} is not deterministic", case["id"]);
                case["expected"] = serde_json::from_str(&first).unwrap();
            }
            case
        })
        .collect();
    save(&cases);
}

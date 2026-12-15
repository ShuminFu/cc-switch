//! Integrity checks for the proxy golden-fixture corpus (PROV-20 / TEST-02 / PRODUCT-04).
//!
//! The conversion functions live in the crate-private `proxy` module, so the golden
//! comparisons themselves run in-crate: `cargo test --lib proxy::testing` (see
//! `src/proxy/testing.rs`; `UPDATE_GOLDEN=1` rewrites the expected files). This
//! integration test keeps the corpus itself honest so a broken or half-added fixture is
//! caught even when only the integration tests run: every case has a parseable input and
//! expected file, SSE inputs are well-formed, and each bridge keeps its minimum coverage.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

const BRIDGES: &[&str] = &[
    "anthropic_chat",
    "anthropic_responses",
    "anthropic_gemini",
    "codex_chat",
    "codex_anthropic",
];
const KINDS: &[&str] = &["request", "response", "stream"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/proxy")
}

/// (bridge, kind) -> case names found on disk.
fn cases() -> BTreeMap<(String, String), Vec<String>> {
    let mut out = BTreeMap::new();
    for bridge in BRIDGES {
        for kind in KINDS {
            let dir = root().join(bridge).join(kind);
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("missing fixture dir {}: {e}", dir.display()))
            {
                let name = entry.unwrap().file_name().to_string_lossy().to_string();
                if let Some(case) = name
                    .strip_suffix(".input.json")
                    .or_else(|| name.strip_suffix(".input.sse"))
                {
                    names.push(case.to_string());
                }
            }
            names.sort();
            out.insert((bridge.to_string(), kind.to_string()), names);
        }
    }
    out
}

#[test]
fn every_case_has_parseable_input_and_expected() {
    for ((bridge, kind), names) in cases() {
        for case in names {
            let dir = root().join(&bridge).join(&kind);
            let expected = dir.join(format!("{case}.expected.json"));
            let text = std::fs::read_to_string(&expected)
                .unwrap_or_else(|e| panic!("{}: {e}", expected.display()));
            let value: Value = serde_json::from_str(&text)
                .unwrap_or_else(|e| panic!("{}: invalid JSON: {e}", expected.display()));
            if kind == "stream" {
                assert!(
                    value.as_array().is_some_and(|events| !events.is_empty()),
                    "{}: a stream expectation is a non-empty event array",
                    expected.display()
                );
                let input = dir.join(format!("{case}.input.sse"));
                let sse = std::fs::read_to_string(&input).unwrap();
                if sse.trim_start().starts_with('{') {
                    // A JSON body answering a streaming request (CCS-055): the
                    // converters replay it as SSE. It must be one valid document.
                    serde_json::from_str::<Value>(&sse)
                        .unwrap_or_else(|e| panic!("{}: invalid JSON body: {e}", input.display()));
                    continue;
                }
                // C4: an `indented_*` case tests a gateway that indents its
                // `data:` lines; every other case must be well-formed.
                let indented_quirk = case.starts_with("indented_");
                for block in sse.split("\n\n").filter(|b| !b.trim().is_empty()) {
                    for line in block.lines() {
                        let line = if indented_quirk {
                            line.trim_start()
                        } else {
                            line
                        };
                        assert!(
                            line.starts_with("data:")
                                || line.starts_with("event:")
                                || line.starts_with(':'),
                            "{}: unexpected SSE line {line:?}",
                            input.display()
                        );
                        if let Some(data) = line.strip_prefix("data: ") {
                            if data != "[DONE]" {
                                serde_json::from_str::<Value>(data).unwrap_or_else(|e| {
                                    panic!("{}: bad data line {data:?}: {e}", input.display())
                                });
                            }
                        }
                    }
                }
            } else {
                let input = dir.join(format!("{case}.input.json"));
                serde_json::from_str::<Value>(&std::fs::read_to_string(&input).unwrap())
                    .unwrap_or_else(|e| panic!("{}: invalid JSON: {e}", input.display()));
            }
        }
    }
}

#[test]
fn corpus_keeps_minimum_coverage() {
    let cases = cases();
    let total: usize = cases.values().map(Vec::len).sum();
    assert!(total >= 40, "golden corpus shrank to {total} cases");
    for ((bridge, kind), names) in &cases {
        assert!(
            names.len() >= 3,
            "{bridge}/{kind} has only {} cases",
            names.len()
        );
    }
    // Gateway quirks referenced by converter comments and findings.
    for required in [
        "anthropic_chat/stream/tool_calls_without_index",
        "anthropic_chat/stream/double_finish_reason",
        "anthropic_chat/stream/transport_error_mid_stream",
        "anthropic_gemini/stream/parallel_no_id_calls",
        "codex_chat/stream/tool_calls_without_index",
        "codex_anthropic/stream/error_event",
        // CCS-059: lossy IR edges and quirks without another fixture.
        //
        // The C1-C18 numbering comes from the review of upstream #2234 (the
        // non-stream SSE aggregator in proxy/handlers.rs). Its code comments
        // name C1-C4, C7-C9 and C12-C18 only. C5, C6, C10, C11 and C13 are
        // defined nowhere in this tree or in the source finding (B3-17), so
        // they cannot be required here yet: CCS-059 criterion 7 stays open
        // for them. C7 and C8 are aggregator diagnostics, covered by unit
        // tests in handlers.rs rather than converter goldens.
        "anthropic_chat/response/content_filter",
        "anthropic_chat/stream/content_filter",
        "anthropic_chat/stream/done_only_termination",
        "anthropic_chat/stream/huge_tool_call_index",
        "anthropic_chat/stream/indented_data_line",
        "anthropic_chat/stream/float_created_placeholder",
        "anthropic_chat/stream/object_arguments_snapshot",
        "anthropic_chat/stream/unterminated_final_event",
        "anthropic_chat/stream/json_completion_body",
        "anthropic_chat/request/text_citations",
        "anthropic_chat/request/unsigned_thinking",
        "anthropic_chat/request/image_tool_result",
        "anthropic_gemini/response/safety_blocked",
        "anthropic_gemini/response/recitation",
        "anthropic_gemini/response/inline_data_and_code",
        "anthropic_gemini/stream/safety",
        "anthropic_responses/response/incomplete_content_filter",
        "codex_anthropic/response/text_citations",
    ] {
        let mut parts = required.split('/');
        let key = (
            parts.next().unwrap().to_string(),
            parts.next().unwrap().to_string(),
        );
        let case = parts.next().unwrap();
        assert!(
            cases
                .get(&key)
                .is_some_and(|names| names.iter().any(|n| n == case)),
            "missing required fixture {required}"
        );
    }
}
